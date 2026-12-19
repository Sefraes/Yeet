use super::*;
use rusqlite::OptionalExtension;
use std::collections::VecDeque;
use std::io::SeekFrom;
use tokio::task::JoinSet;

#[derive(Default, Serialize, Clone)]
pub(crate) struct Item {
    game: Option<games::Game>,
    installed: bool,
    update: Option<String>,
    source_ids: Vec<String>,
    partial: bool,
    description: String,
    visibility: String,
    audience: Vec<String>,
    managed: bool,
    owned: bool,
    available: bool,
    id: String,
    name: String,
    author: String,
    folder: bool,
    size: u64,
    done: u64,
    sources: usize,
    status: String,
    error: String,
    seed: bool,
    seen: i64,
}
impl Item {
    fn new(o: &Offer) -> Self {
        let m = &o.manifest;
        Self {
            id: o.id(),
            game: m.game(),
            managed: m.nonce.is_some(),
            available: true,
            name: m.name.clone(),
            author: m.author.clone(),
            folder: m.folder(),
            size: m.size(),
            ..Default::default()
        }
    }
}
struct Task {
    id: String,
    offer: Offer,
    folder: PathBuf,
    selection: Option<BTreeSet<usize>>,
}
impl Task {
    fn includes(&self, i: usize) -> bool {
        self.selection.as_ref().is_none_or(|s| s.contains(&i))
    }
    fn files(&self) -> impl Iterator<Item = &Entry> {
        self.offer
            .manifest
            .files
            .iter()
            .enumerate()
            .filter(|(i, _)| self.includes(*i))
            .map(|(_, e)| e)
    }
}
impl Library {
    pub(super) fn offers(&self) -> ResultOf<Arc<[Remote]>> {
        let db = self.db.lock().unwrap();
        let mut cache = self.remote_cache.lock().unwrap();
        if let Some(rows) = cache.as_ref() {
            return Ok(rows.clone());
        }
        let mut stmt = db.prepare("SELECT peer,body,seen FROM offers")?;
        let rows: Arc<[Remote]> = stmt
            .query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get(2)?))
            })?
            .map(|row| {
                let (peer, body, seen) = row?;
                Ok((peer, serde_json::from_str(&body)?, seen))
            })
            .collect::<ResultOf<_>>()?;
        *cache = Some(rows.clone());
        Ok(rows)
    }
    fn claim(&self) -> ResultOf<Option<Task>> {
        let db = self.db.lock().unwrap();
        let row: Option<(String, String, String)> = db
            .query_row(
                "SELECT id,body,folder FROM jobs
             WHERE status='queued' OR (status='waiting' AND retry<=unixepoch())
             ORDER BY status,rowid LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((id, s, folder)) = row else {
            return Ok(None);
        };
        let offer = serde_json::from_str(&s)?;
        let selection = db
            .query_row("select entries from selections where job=?", [&id], |r| {
                r.get::<_, String>(0)
            })
            .optional()?
            .map(|s| serde_json::from_str(&s))
            .transpose()?;
        if !self.running.lock().unwrap().insert(id.clone()) {
            return Ok(None);
        }
        db.execute(
            "UPDATE jobs SET status='loading',error='' WHERE id=?",
            [&id],
        )?;
        Ok(Some(Task {
            id,
            offer,
            folder: folder.into(),
            selection,
        }))
    }
    fn active(&self, id: &str) -> ResultOf<bool> {
        Ok(self.db.lock().unwrap().query_row(
            "SELECT EXISTS(SELECT 1 FROM jobs WHERE id=? AND status='loading')",
            [id],
            |r| r.get(0),
        )?)
    }
    fn finish(&self, task: &Task, status: &str, error: &str) -> ResultOf {
        self.db.lock().unwrap().execute(
            "UPDATE jobs SET status=?,error=?,retry=unixepoch()+20 WHERE id=? AND status='loading'",
            params![status, error, task.id],
        )?;
        Ok(())
    }
    fn checkpoint(&self, task: &Task, file: usize, n: u64, data: &[u8], done: u64) -> ResultOf {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        tx.execute(
            "INSERT OR REPLACE INTO pieces VALUES(?,?,?,?)",
            params![task.id, file, n, blake3::hash(data).as_bytes()],
        )?;
        tx.execute("UPDATE jobs SET done=? WHERE id=?", params![done, task.id])?;
        tx.commit()?;
        Ok(())
    }
    fn saved(&self, task: &Task, file: usize) -> ResultOf<BTreeMap<u64, Vec<u8>>> {
        let db = self.db.lock().unwrap();
        let mut stmt = db.prepare("SELECT part,digest FROM pieces WHERE job=? AND entry=?")?;
        Ok(stmt
            .query_map(params![task.id, file], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?)
    }
}
impl App {
    pub(super) fn remote_offer(&self, id: &str) -> ResultOf<Offer> {
        let local = self.view.lock().unwrap().id.clone();
        for (peer, o, _) in self.library.offers()?.iter() {
            if o.id() == id && self.friend(peer).is_ok() && self.library.allowed(o, peer, false) {
                o.verify(&local, peer)?;
                return Ok(o.clone());
            }
        }
        Err("Нет доступных источников. Обновите список после подключения друга.".into())
    }
    pub fn publication_files(&self, id: &str) -> ResultOf<serde_json::Value> {
        let o = self.remote_offer(id)?;
        Ok(serde_json::json!(o.manifest.files.iter().enumerate().map(|(index,e)|serde_json::json!({
            "index":index,"path":if index==0 { &o.manifest.name } else { &e.path },"folder":e.hash.is_none(),"size":e.size
        })).collect::<Vec<_>>()))
    }
    pub fn download_selected(&self, id: &str, indices: Vec<usize>) -> ResultOf {
        let o = self.remote_offer(id)?;
        let m = &o.manifest;
        if !m.folder() || indices.is_empty() || indices.len() > m.files.len() {
            return Err("Выберите файлы".into());
        }
        let mut selected = BTreeSet::from([0]);
        let paths: BTreeMap<_, _> = m
            .files
            .iter()
            .enumerate()
            .map(|(i, e)| (e.path.as_str(), i))
            .collect();
        let mut size = 0;
        for i in indices {
            let e = m.files.get(i).ok_or("Неверный номер файла")?;
            if !selected.insert(i) {
                continue;
            }
            size += e.size;
            let mut path = e.path.as_str();
            while let Some((parent, _)) = path.rsplit_once('/') {
                selected.insert(*paths.get(parent).ok_or("Нет родительской папки")?);
                path = parent;
            }
        }
        if selected.len() == m.files.len() {
            return self.library_action(id, "download", false);
        }
        if selected.len() == 1 {
            return Err("Пустой выбор".into());
        }
        let dest = PathBuf::from(&self.view.lock().unwrap().folder);
        if dest == self.folder {
            fs::create_dir_all(&dest)?
        }
        let dest = dest.canonicalize()?;
        if dest.starts_with(self.dir.canonicalize()?) || dest.join(&m.name).try_exists()? {
            return Err("Путь занят или недоступен".into());
        }
        let mut db = self.library.db.lock().unwrap();
        let tx = db.transaction()?;
        tx.execute(
            "insert into jobs(id,body,folder,status,seed) values(?,?,?,'queued',0)",
            params![
                id,
                serde_json::to_string(&o)?,
                dest.to_str().ok_or("Неверный путь")?
            ],
        )?;
        tx.execute(
            "insert into selections values(?,?,?)",
            params![id, serde_json::to_string(&selected)?, size],
        )?;
        tx.commit()?;
        self.library.wake.notify_one();
        self.changed.notify_one();
        Ok(())
    }
    pub fn library_items(&self) -> ResultOf<Vec<Item>> {
        let view = self.view.lock().unwrap().clone();
        let mut list = BTreeMap::new();
        for (peer, o, seen) in self.library.offers()?.iter() {
            if !view.contacts.contains_key(peer)
                || !self.library.allowed(o, peer, false)
                || (o.manifest.nonce.is_none() && !o.manifest.allows(&view.id))
            {
                continue;
            }
            let item = list.entry(o.id()).or_insert_with(|| Item::new(o));
            item.seen = (*seen).max(item.seen);
            item.sources += usize::from(view.online.get(peer) == Some(&true));
        }
        let db = self.library.db.lock().unwrap();
        let mut stmt = db.prepare(
            "SELECT id,status,done,error,seed,body,bytes,exists(select 1 from game_installs g where g.job=jobs.id) FROM jobs LEFT JOIN selections ON job=id",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let item = match list.entry(row.get::<_, String>(0)?) {
                std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::btree_map::Entry::Vacant(e) => {
                    e.insert(Item::new(&serde_json::from_str(&row.get::<_, String>(5)?)?))
                }
            };
            item.status = row.get(1)?;
            item.installed = row.get::<_, bool>(7)? && item.status == "done";
            item.done = row.get(2)?;
            item.error = row.get(3)?;
            item.seed = row.get(4)?;
            if let Some(size) = row.get::<_, Option<u64>>(6)? {
                item.partial = true;
                item.size = size;
            }
        }
        drop(rows);
        drop(stmt);
        drop(db);
        for (o, _, on) in self.library.seeds()?.iter() {
            let item = list.entry(o.id()).or_insert_with(|| Item::new(o));
            if item.status.is_empty() {
                item.status = "shared".into();
            }
            item.seed = *on;
            if !item.managed && item.author == view.id {
                item.owned = true;
                item.audience = view
                    .account
                    .people
                    .iter()
                    .filter(|p| {
                        p.relation == "friend" && p.devices.iter().any(|d| o.manifest.allows(d))
                    })
                    .map(|p| p.username.clone())
                    .collect();
                item.visibility = if item.audience.is_empty() {
                    "private"
                } else {
                    "selected"
                }
                .into();
            }
        }
        let db = self.library.db.lock().unwrap();
        let access = self.library.access.lock().unwrap();
        for c in access.cards.values() {
            let item = list.entry(c.id.clone()).or_insert_with(|| Item {
                id: c.id.clone(),
                author: c.author.clone(),
                size: c.size,
                folder: c.folder,
                managed: true,
                ..Default::default()
            });
            item.available = access
                .at
                .is_some_and(|at| at.elapsed() < Duration::from_secs(90));
            item.name = c.title.clone();
            item.description = c.description.clone();
            if item.available {
                item.source_ids = c
                    .sources
                    .iter()
                    .filter(|id| view.contacts.contains_key(*id))
                    .cloned()
                    .collect();
            }
            item.visibility = c.visibility.clone();
            item.audience = c.audience.clone();
            item.seen = c.seen;
            item.owned = c.author == view.id;
            if item.owned {
                item.sources += usize::from(item.seed);
            }
        }
        let mut st = db.prepare("select id,paused from wishes")?;
        for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)))? {
            let (id, paused) = row?;
            if let Some(item) = list.get_mut(&id) {
                item.status = if paused { "paused" } else { "waiting" }.into();
            }
        }
        list.retain(|id, x| {
            if x.managed && !access.cards.contains_key(id) {
                x.available = false;
                x.sources = 0;
                return !x.status.is_empty() && x.status != "shared";
            }
            true
        });
        let mut items: Vec<_> = list.into_values().collect();
        let mut latest = BTreeMap::new();
        for item in &items {
            if let Some(game) = &item.game
                && item.available
                && item.status.is_empty()
            {
                let key = (
                    item.author.clone(),
                    game.title.clone(),
                    game.platform.clone(),
                );
                let version = semver::Version::parse(&game.version)?;
                if latest.get(&key).is_none_or(|(v, _)| v < &version) {
                    latest.insert(key, (version, item.id.clone()));
                }
            }
        }
        for item in &mut items {
            if let Some(game) = &item.game
                && item.installed
                && let Some((v, id)) = latest.get(&(
                    item.author.clone(),
                    game.title.clone(),
                    game.platform.clone(),
                ))
                && v > &semver::Version::parse(&game.version)?
            {
                item.update = Some(id.clone());
            }
        }
        items.sort_by_key(|i| std::cmp::Reverse(i.seen));
        Ok(items)
    }
    pub fn library_action(&self, id: &str, action: &str, seed: bool) -> ResultOf {
        let view = self.view.lock().unwrap().clone();
        let db = self.library.db.lock().unwrap();
        if action == "download" && self.library.access.lock().unwrap().cards.contains_key(id) {
            let dest = PathBuf::from(&view.folder);
            if dest == self.folder {
                fs::create_dir_all(&dest)?
            }
            let dest = dest.canonicalize()?;
            if dest.starts_with(self.dir.canonicalize()?) {
                return Err("Папка недоступна".into());
            }
            db.execute(
                "insert or ignore into wishes(id,folder) values(?,?)",
                params![id, dest.to_str().ok_or("Путь")?],
            )?;
            drop(db);
            self.library.promote(id)?;
            self.changed.notify_one();
            self.library.wake.notify_one();
            return Ok(());
        }
        match action {
            "remove_legacy" => {
                drop(db);
                self.legacy_seed(id)?;
                return self.remove_seed(id);
            }
            "download" => {
                let (s, peer): (String, String) = db.query_row(
                    "SELECT body,peer FROM offers WHERE id=? LIMIT 1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                if !view.contacts.contains_key(&peer) {
                    return Err("Нет контакта".into());
                }
                let offer: Offer = serde_json::from_str(&s)?;
                if offer.manifest.nonce.is_some() {
                    return Err("Нет доступа к публикации".into());
                }
                offer.verify(&view.id, &peer)?;
                let dest = PathBuf::from(&view.folder);
                if dest == self.folder {
                    fs::create_dir_all(&dest)?
                }
                let dest = dest.canonicalize()?;
                if dest.starts_with(self.dir.canonicalize()?)
                    || dest.join(&offer.manifest.name).try_exists()?
                {
                    return Err("Выберите другую папку: путь занят или недоступен".into());
                }
                db.execute(
                    "INSERT INTO jobs(id,body,folder,status,seed) VALUES(?,?,?,'queued',?)",
                    params![id, s, dest.to_str().ok_or("Неверный путь")?, seed],
                )?;
            }
            "cancel" => {
                db.execute("delete from wishes where id=?", [id])?;
                db.execute(
                    "update jobs set status='cancelled' where id=? and status<>'done'",
                    [id],
                )?;
            }
            "pause" => {
                db.execute("update wishes set paused=1 where id=?", [id])?;
                db.execute("UPDATE jobs SET status='paused' WHERE id=? AND status IN ('queued','loading','waiting')",[id])?;
            }
            "resume" => {
                db.execute("update wishes set paused=0 where id=?", [id])?;
                db.execute("UPDATE jobs SET status='queued' WHERE id=? AND status IN ('paused','error','waiting','cancelled')",[id])?;
                drop(db);
                self.library.promote(id)?;
                self.library.wake.notify_one();
                self.changed.notify_one();
                return Ok(());
            }
            "seed" => {
                if db.query_row(
                    "select exists(select 1 from selections where job=?)",
                    [id],
                    |r| r.get::<_, bool>(0),
                )? {
                    return Err("Неполную папку нельзя раздавать".into());
                }
                if seed && db.query_row("select exists(select 1 from seeds where id=? and json_extract(body,'$.manifest.nonce') is not null)",[id],|r|r.get::<_,bool>(0))?&&!self.library.access.lock().unwrap().cards.contains_key(id){return Err("Публикация недоступна".into())}
                db.execute("UPDATE seeds SET enabled=? WHERE id=?", params![seed, id])?;
                self.library.local_cache.lock().unwrap().take();
                db.execute("UPDATE jobs SET seed=? WHERE id=?", params![seed, id])?;
            }
            _ => return Err("Неверное действие".into()),
        }
        drop(db);
        self.library.wake.notify_one();
        self.changed.notify_one();
        Ok(())
    }
    pub(in crate::transfer) async fn schedule(self: Arc<Self>) {
        let mut tasks = JoinSet::new();
        loop {
            while tasks.len() < 3 && !self.installing.load(std::sync::atomic::Ordering::SeqCst) {
                let task = match self.library.claim() {
                    Ok(Some(task)) => task,
                    Ok(None) => break,
                    Err(e) => {
                        eprintln!("Очередь: {e}");
                        break;
                    }
                };
                self.changed.notify_one();
                let app = self.clone();
                tasks.spawn(async move {
                    let res = if app.installing.load(std::sync::atomic::Ordering::SeqCst) {
                        Ok(false)
                    } else {
                        app.download(&task).await
                    };
                    let result = match res {
                        Ok(true) => Ok(()),
                        Ok(false) => app.library.finish(&task, "waiting", ""),
                        Err(e) => app.library.finish(&task, "error", &e.to_string()),
                    };
                    if let Err(e) = result {
                        eprintln!("SQLite: {e}")
                    }
                    app.library.running.lock().unwrap().remove(&task.id);
                    app.changed.notify_one();
                });
            }
            tokio::select! {
                _=self.library.wake.notified()=>{},
                _=tokio::time::sleep(Duration::from_secs(5))=>{},
                _=tasks.join_next(),if !tasks.is_empty()=>{}
            }
        }
    }

    async fn download(self: &Arc<Self>, task: &Task) -> ResultOf<bool> {
        let id = &task.id;
        let m = &task.offer.manifest;
        if m.nonce.is_some() && !self.library.access.lock().unwrap().cards.contains_key(id) {
            return Ok(false);
        }
        task.offer.verify(
            &self.endpoint.get().ok_or("Нет сети")?.id().to_string(),
            &m.author,
        )?;
        if task.folder.canonicalize()? != task.folder
            || task.folder.starts_with(self.dir.canonicalize()?)
        {
            return Err("Папка загрузок изменилась".into());
        }
        let parts = task.folder.join(".yeet-parts");
        if !parts.try_exists()? {
            fs::create_dir_all(&parts)?
        }
        plain(&parts)?;
        let stage = parts.join(format!("{id}.data"));
        let dest = task.folder.join(&m.name);
        // A crash between moving a verified file and committing SQLite can
        // leave a complete destination. Never write into an existing target.
        if dest.try_exists()? {
            let marked: bool = self.library.db.lock().unwrap().query_row(
                "SELECT EXISTS(SELECT 1 FROM finalizing WHERE job=?)",
                [id],
                |r| r.get(0),
            )?;
            if !marked {
                return Err("Такой файл уже существует".into());
            }
            let app = self.clone();
            let root = dest.clone();
            let files = tokio::task::spawn_blocking(move || app.library.scan(&root)).await??;
            if files.iter().ne(task.files()) {
                return Err("Файл в папке загрузок изменился".into());
            }
            return self.complete(task, &dest, None);
        }
        let mut done = 0;
        for (i, entry) in m.files.iter().enumerate() {
            if !task.includes(i) {
                continue;
            }
            if !self.library.active(id)? {
                return Ok(false);
            }
            let path = if i == 0 {
                stage.clone()
            } else {
                let (parent, name) = entry.path.rsplit_once('/').unwrap_or(("", &entry.path));
                safe_child(&stage, parent)?.join(name)
            };
            if entry.hash.is_none() {
                if !path.try_exists()? {
                    fs::create_dir(&path)?
                }
                if !plain(&path)?.is_dir() {
                    return Err("Ожидалась папка".into());
                }
                continue;
            }
            if path.try_exists()? {
                plain(&path)?;
            }
            let mut out = tokio::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(&path)
                .await?;
            let mut pending = VecDeque::new();
            let saved = self.library.saved(task, i)?;
            let mut buf = vec![0; PIECE.min(entry.size) as usize];
            for n in 0..entry.size.div_ceil(PIECE) {
                let len = (entry.size - n * PIECE).min(PIECE) as usize;
                if let Some(expected) = saved.get(&n) {
                    if n % 32 == 0 && !self.library.active(id)? {
                        return Ok(false);
                    }
                    out.seek(SeekFrom::Start(n * PIECE)).await?;
                    if out.read_exact(&mut buf[..len]).await.is_ok()
                        && blake3::hash(&buf[..len]).as_bytes() == expected.as_slice()
                    {
                        done += len as u64;
                        continue;
                    }
                }
                pending.push_back(n);
            }
            self.library
                .db
                .lock()
                .unwrap()
                .execute("UPDATE jobs SET done=? WHERE id=?", params![done, id])?;
            if !pending.is_empty()
                && !self
                    .collect_pieces(task, i, &mut out, pending, &mut done)
                    .await?
            {
                return Ok(false);
            }
            out.set_len(entry.size).await?;
            out.sync_all().await?;
            drop(out);
            let app = self.clone();
            let expected = entry.hash;
            let size = entry.size;
            tokio::task::spawn_blocking(move || -> ResultOf {
                #[cfg(windows)]
                fs::write(
                    format!("{}:Zone.Identifier", path.display()),
                    b"[ZoneTransfer]\r\nZoneId=3\r\n",
                )?;
                app.library.index_file(&path, size, expected)?;
                Ok(())
            })
            .await??;
        }
        self.complete(task, &dest, Some(&stage))
    }

    fn complete(&self, task: &Task, dest: &Path, stage: Option<&Path>) -> ResultOf<bool> {
        let id = &task.id;
        let done: u64 = task.files().map(|e| e.size).sum();
        let mut db = self.library.db.lock().unwrap();
        let Some(seed) = db
            .query_row(
                "SELECT seed FROM jobs WHERE id=? AND status='loading'",
                [id],
                |r| r.get::<_, bool>(0),
            )
            .optional()?
        else {
            return Ok(false);
        };
        if let Some(stage) = stage {
            if dest.try_exists()? {
                return Err("Такой файл уже существует".into());
            }
            db.execute("INSERT OR IGNORE INTO finalizing(job) VALUES(?)", [id])?;
            if task.offer.manifest.folder() {
                fs::rename(stage, dest)?
            } else {
                fs::hard_link(stage, dest)?;
                fs::remove_file(stage)?;
            }
        }
        let tx = db.transaction()?;
        if task.selection.is_none() {
            tx.execute(
                "INSERT OR REPLACE INTO seeds VALUES(?,?,?,?)",
                params![
                    id,
                    serde_json::to_string(&task.offer)?,
                    dest.to_str().ok_or("Неверный путь")?,
                    seed
                ],
            )?;
        }
        tx.execute(
            "UPDATE jobs SET status='done', done=? WHERE id=?",
            params![done, id],
        )?;
        tx.execute("DELETE FROM pieces WHERE job=?", [id])?;
        tx.execute("DELETE FROM finalizing WHERE job=?", [id])?;
        tx.commit()?;
        drop(db);
        if self.view.lock().unwrap().drive["participate"] == true {
            let _ = self.library.record_bytes(id, true, done);
        }
        self.library.local_cache.lock().unwrap().take();
        Ok(true)
    }

    // One in-flight range per peer. Fast peers immediately take another range.
    // Failed ranges return to the head; only the failing peer sits out this round.
    async fn collect_pieces(
        self: &Arc<Self>,
        task: &Task,
        i: usize,
        out: &mut tokio::fs::File,
        mut pending: VecDeque<u64>,
        done: &mut u64,
    ) -> ResultOf<bool> {
        let entry = &task.offer.manifest.files[i];
        let hash = entry.hash.ok_or("Нет хеша")?;
        let size = entry.size;
        let mut peers = BTreeSet::new();
        for (peer, offer, _) in self.library.offers()?.iter() {
            if self.friend(peer).is_ok()
                && (task.offer.manifest.nonce.is_none()
                    || (offer.id() == task.id && self.library.allowed(offer, peer, false)))
                && offer
                    .manifest
                    .files
                    .iter()
                    .any(|f| f.hash == Some(hash) && f.size == size)
            {
                peers.insert(peer.clone());
            }
        }
        let mut available: VecDeque<_> = peers.into_iter().map(|p| (p, None)).collect();
        let mut workers = JoinSet::new();
        loop {
            if (task.offer.manifest.nonce.is_some()
                && !self
                    .library
                    .access
                    .lock()
                    .unwrap()
                    .cards
                    .contains_key(&task.id))
                || !self.library.active(&task.id)?
            {
                return Ok(false);
            }
            while workers.len() < 6 && !pending.is_empty() && !available.is_empty() {
                let (peer, conn) = available.pop_front().unwrap();
                let n = pending.pop_front().unwrap();
                let app = self.clone();
                workers.spawn(async move {
                    let result = timeout(Duration::from_secs(60), async {
                        app.friend(&peer)?;
                        let ep = app.endpoint.get().ok_or("Нет сети")?;
                        let conn = match conn {
                            Some(c) => c,
                            None => {
                                app.dial(ep, peer.parse::<iroh::EndpointId>()?.into(), DATA)
                                    .await?
                            }
                        };
                        app.throttle_download((size - n * PIECE).min(PIECE) as usize)
                            .await;
                        let data = fetch(conn.clone(), hash, size, n).await?;
                        Ok::<_, Box<dyn std::error::Error + Send + Sync>>((conn, data))
                    })
                    .await;
                    (peer, n, result)
                });
            }
            if workers.is_empty() {
                return Ok(pending.is_empty());
            }
            let result = tokio::select! {
                r=workers.join_next()=>r.unwrap()?,
                _=tokio::time::sleep(Duration::from_millis(400))=>continue,
            };
            let (peer, n, response) = result;
            let (conn, data) = match response {
                Ok(Ok(value)) => value,
                failed => {
                    eprintln!("Yeet: источник недоступен: {failed:?}");
                    pending.push_front(n);
                    continue;
                }
            };
            out.seek(SeekFrom::Start(n * PIECE)).await?;
            out.write_all(&data).await?;
            out.flush().await?;
            *done += data.len() as u64;
            self.library.checkpoint(task, i, n, &data, *done)?;
            self.changed.notify_one();
            available.push_back((peer, Some(conn)));
        }
    }
}

#[cfg(test)]
mod tests;
