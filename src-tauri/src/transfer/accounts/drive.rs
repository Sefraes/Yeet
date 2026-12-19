use super::*;
impl App {
    pub async fn drive(&self, op: &str, data: Value) -> Reply {
        let a = &self.accounts;
        let session = a.session.lock().await;
        if !session.bound || session.access.is_empty() {
            return Err(EXPIRED.into());
        }
        let device = self.endpoint.get().ok_or(UNAVAILABLE)?.id().to_string();
        let data = if op == "sync" {
            tokio::task::block_in_place(|| self.library.sync_body())
                .map_err(|_| "Не удалось прочитать каталог")?
        } else {
            data
        };
        let mut result = a
            .post(
                "/rest/v1/rpc/yeet_drive",
                &session.access,
                json!({"op":op,"device":device,"data":data}),
            )
            .await?;
        self.library
            .apply_cloud(&result, &data)
            .map_err(|_| "Не удалось обновить каталог")?;
        if op == "delete" {
            self.remove_seed(data["id"].as_str().ok_or("Неверная публикация")?)
                .map_err(|_| "Не удалось снять публикацию")?
        }
        let avatars = result["avatars"].take();
        result["items"] = Value::Null;
        let token = session.access.clone();
        drop(session);
        {
            let mut v = self.view.lock().unwrap();
            v.drive = result;
        }
        self.changed.notify_one();
        if op == "sync" {
            self.refresh_avatars(&token, &avatars).await;
        }
        Ok(Value::Null)
    }
    async fn avatar_api(&self, token: &str, nick: &str, bytes: Option<Vec<u8>>) -> Reply<Vec<u8>> {
        let a = &self.accounts;
        let req = a
            .client
            .post(format!("{}/functions/v1/yeet-avatar", a.base))
            .header("apikey", &a.key)
            .bearer_auth(token)
            .header("x-yeet-handle", nick);
        let req = match bytes {
            Some(d) => req.header("x-yeet-action", "write").body(d),
            None => req.header("x-yeet-action", "read"),
        };
        let res = req.send().await.map_err(|_| UNAVAILABLE)?;
        if !res.status().is_success() {
            return Err(
                "Не удалось получить или сохранить аватар. Проверьте формат и размер до 5 МБ."
                    .into(),
            );
        }
        let data = res.bytes().await.map_err(|_| UNAVAILABLE)?;
        if data.len() > 5242880 {
            return Err("Слишком большой аватар".into());
        }
        Ok(data.to_vec())
    }
    pub async fn change_photo(&self, data: Vec<u8>) -> Reply<()> {
        if data.len() > 5242880 {
            return Err("Аватар должен быть до 5 МБ".into());
        }
        let nick = self.view.lock().unwrap().account.username.clone();
        if nick.is_empty() {
            return self.picture("0", &data).map_err(|e| e.to_string());
        }
        let s = self.accounts.session.lock().await;
        self.avatar_api(&s.access, &nick, Some(data.clone()))
            .await?;
        self.picture("0", &[]).map_err(|e| e.to_string())?;
        self.set_cached("0", &data).map_err(|e| e.to_string())
    }
    fn set_cached(&self, id: &str, data: &[u8]) -> ResultOf {
        let file = self.dir.join("avatars").join(format!("{id}.cloud"));
        if data.is_empty() {
            if file.exists() {
                fs::remove_file(file)?
            }
            self.view.lock().unwrap().pictures.remove(id);
        } else {
            save(file, data)?;
            self.view
                .lock()
                .unwrap()
                .pictures
                .insert(id.into(), digest(data));
        }
        self.changed.notify_one();
        Ok(())
    }
    async fn refresh_avatars(&self, token: &str, avatars: &Value) {
        let account = self.view.lock().unwrap().account.clone();
        let mut names = vec![(account.username.clone(), vec!["0".to_owned()])];
        for p in &account.people {
            if p.relation == "friend" {
                names.push((p.username.clone(), p.devices.clone()))
            }
        }
        for (nick, ids) in names {
            let hash = avatars[&nick].as_str().unwrap_or("");
            let mut loaded = None;
            for id in ids {
                if id != "0" && id.parse::<iroh::EndpointId>().is_err() {
                    continue;
                }
                let path = self.dir.join("avatars").join(format!("{id}.cloud"));
                if hash.is_empty() {
                    if path.exists() {
                        let _ = self.set_cached(&id, &[]);
                    }
                    continue;
                }
                if self
                    .view
                    .lock()
                    .unwrap()
                    .pictures
                    .get(&id)
                    .is_some_and(|s| s == hash)
                {
                    continue;
                }
                if let Ok(bytes) = fs::read(path) {
                    if digest(&bytes) == hash {
                        self.view.lock().unwrap().pictures.insert(id, hash.into());
                        self.changed.notify_one();
                        continue;
                    }
                }
                if loaded.is_none() {
                    loaded = self.avatar_api(token, &nick, None).await.ok()
                }
                if let Some(bytes) = &loaded {
                    if digest(bytes) == hash {
                        let _ = self.set_cached(&id, bytes);
                    }
                }
            }
        }
    }
}
