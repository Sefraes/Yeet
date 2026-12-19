use super::*;
use serde_json::{Value, json};
#[derive(Clone, Deserialize, Serialize, Default)]
pub(in crate::transfer) struct Card {
    pub id: String,
    pub title: String,
    pub description: String,
    pub size: u64,
    pub folder: bool,
    pub author: String,
    pub visibility: String,
    pub audience: Vec<String>,
    pub seen: i64,
    pub readers: Vec<String>,
    pub sources: Vec<String>,
}
#[derive(Default)]
pub(in crate::transfer) struct Access {
    pub at: Option<Instant>,
    pub cards: BTreeMap<String, Card>,
}
impl Library {
    pub(super) fn allowed(&self, o: &Offer, peer: &str, serving: bool) -> bool {
        if o.manifest.nonce.is_none() {
            return o.manifest.allows(peer);
        }
        let g = self.access.lock().unwrap();
        g.at.is_some_and(|t| t.elapsed() < Duration::from_secs(90))
            && g.cards.get(&o.id()).is_some_and(|c| {
                c.author == o.manifest.author
                    && if serving {
                        c.readers.iter().any(|d| d == peer)
                    } else {
                        c.sources.iter().any(|d| d == peer)
                    }
            })
    }
    pub(in crate::transfer) fn reset_access(&self) {
        *self.access.lock().unwrap() = Access::default();
    }
    pub(in crate::transfer) fn sync_body(&self) -> ResultOf<Value> {
        let mut ids = vec![];
        for (o, path, on) in self.seeds()?.iter() {
            if *on && o.manifest.nonce.is_some() {
                let valid = o.manifest.files.iter().all(|e| {
                    let Ok(p) = safe_child(path, &e.path) else {
                        return false;
                    };
                    let Ok(meta) = plain(&p) else { return false };
                    match e.hash {
                        None => meta.is_dir(),
                        Some(h) => {
                            meta.is_file()
                                && meta.len() == e.size
                                && self
                                    .index
                                    .join(h.to_string())
                                    .metadata()
                                    .and_then(|v| v.modified())
                                    .ok()
                                    >= meta.modified().ok()
                        }
                    }
                });
                if valid {
                    ids.push(o.id())
                } else {
                    self.db
                        .lock()
                        .unwrap()
                        .execute("update seeds set enabled=0 where id=?", [o.id()])?;
                    self.local_cache.lock().unwrap().take();
                }
            }
        }
        let db = self.db.lock().unwrap();
        let mut stmt = db
            .prepare("select day,sent,received from totals where dirty=1 order by day limit 365")?;
        let days=stmt.query_map([],|r|Ok(json!({"day":r.get::<_,String>(0)?,"sent":r.get::<_,u64>(1)?,"received":r.get::<_,u64>(2)?})))?.collect::<Result<Vec<_>,_>>()?;
        Ok(json!({"seeds":ids,"days":days}))
    }
    pub(in crate::transfer) fn record_bytes(
        &self,
        key: &str,
        incoming: bool,
        bytes: u64,
    ) -> ResultOf {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        if tx.execute("insert or ignore into counted values(?)", [key])? > 0 {
            tx.execute("insert into totals values(date('now'),?,?,1) on conflict(day) do update set sent=sent+excluded.sent,received=received+excluded.received,dirty=1",params![if incoming{0}else{bytes},if incoming{bytes}else{0}])?;
        }
        tx.commit()?;
        Ok(())
    }
    pub(in crate::transfer) fn apply_cloud(&self, res: &Value, sent: &Value) -> ResultOf {
        let cards: Vec<Card> = serde_json::from_value(res["items"].clone())?;
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        if res["participate"] == true {
            for row in sent["days"].as_array().into_iter().flatten() {
                tx.execute(
                    "update totals set dirty=0 where day=? and sent=? and received=?",
                    params![
                        row["day"].as_str(),
                        row["sent"].as_u64(),
                        row["received"].as_u64()
                    ],
                )?;
            }
        }
        let mut access = Access {
            at: Some(Instant::now()),
            ..Default::default()
        };
        for c in cards {
            access.cards.insert(c.id.clone(), c);
        }
        tx.commit()?;
        *self.access.lock().unwrap() = access;
        Ok(())
    }
    pub(super) fn promote(&self, id: &str) -> ResultOf {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        tx.execute("insert or ignore into jobs(id,body,folder,status,seed) select o.id,o.body,w.folder,'queued',0 from offers o join wishes w on w.id=o.id where o.id=? and not w.paused limit 1",[id])?;
        tx.execute(
            "delete from wishes where id=? and exists(select 1 from jobs where jobs.id=wishes.id)",
            [id],
        )?;
        tx.commit()?;
        Ok(())
    }
}
impl App {
    pub(super) fn legacy_seed(&self, id: &str) -> ResultOf<PathBuf> {
        let own = self.endpoint.get().ok_or("Нет сети")?.id().to_string();
        self.library
            .seeds()?
            .iter()
            .find(|(o, _, _)| {
                o.manifest.nonce.is_none() && o.manifest.author == own && o.id() == id
            })
            .map(|(_, root, _)| root.clone())
            .ok_or_else(|| "Старая публикация не найдена".into())
    }
    pub async fn publish_managed(
        self: &Arc<Self>,
        path: PathBuf,
        mut data: Value,
    ) -> Result<(), String> {
        let previous = data["previous"].as_str().map(str::to_string);
        let path = if let Some(id) = &previous {
            self.legacy_seed(id).map_err(|e| e.to_string())?
        } else {
            path
        };
        let app = self.clone();
        let game = data
            .as_object_mut()
            .and_then(|d| d.remove("game"))
            .map(serde_json::from_value)
            .transpose()
            .map_err(|_| "Проверьте карточку игры")?;
        let offer = tokio::task::spawn_blocking(move || {
            app.make_offer(path, vec![], true, game)
                .map_err(|e| e.to_string())
        })
        .await
        .map_err(|_| "Индексация прервана")??;
        let id = offer.id();
        data["id"] = json!(id);
        data["size"] = json!(offer.manifest.size());
        data["folder"] = json!(offer.manifest.folder());
        if data["title"].as_str().unwrap_or("").trim().is_empty() {
            data["title"] = json!(offer.manifest.name)
        }
        if let Err(e) = self.drive("create", data).await {
            let _ = self.remove_seed(&id);
            return Err(e);
        }
        if let Some(old) = previous {
            self.remove_seed(&old).map_err(|e| e.to_string())?;
        }
        self.changed.notify_one();
        Ok(())
    }
    pub(in crate::transfer) fn remove_seed(&self, id: &str) -> ResultOf {
        self.library
            .db
            .lock()
            .unwrap()
            .execute("delete from seeds where id=?", [id])?;
        self.library.local_cache.lock().unwrap().take();
        self.changed.notify_one();
        Ok(())
    }
}
