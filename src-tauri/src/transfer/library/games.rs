use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Game {
    pub(super) title: String,
    description: String,
    pub(super) version: String,
    executable: String,
    cover: String,
    pub(super) platform: String,
}
impl Game {
    pub(super) fn validate(&self, m: &Manifest) -> ResultOf {
        if !m.folder()
            || self.title.trim().is_empty()
            || self.title.len() > 180
            || self.description.len() > 1200
            || self.title.chars().any(char::is_control)
            || self.cover.len() > 65536
            || self.version.len() > 60
            || !m
                .files
                .iter()
                .any(|e| e.hash.is_some() && e.size > 0 && e.path == self.executable)
            || !(self.platform == "windows" && self.executable.to_lowercase().ends_with(".exe")
                || self.platform == "macos")
        {
            return Err(
                "Проверьте название, описание, платформу и путь к исполняемому файлу".into(),
            );
        }
        semver::Version::parse(&self.version).map_err(|_| "Укажите версию в формате 1.0.0")?;
        let bytes = STANDARD.decode(&self.cover)?;
        let mut decoder = jpeg_decoder::Decoder::new(bytes.as_slice());
        decoder.read_info()?;
        let info = decoder.info().ok_or("Обложка")?;
        if info.width > 1024 || info.height > 1024 {
            return Err("Слишком большая обложка".into());
        }
        Ok(())
    }
}
impl Manifest {
    pub(super) fn game(&self) -> Option<Game> {
        let (_, json) = self
            .nonce
            .as_ref()?
            .strip_prefix("game1:")?
            .split_once(':')?;
        let game: Game = serde_json::from_str(json).ok()?;
        game.validate(self).ok()?;
        Some(game)
    }
}
impl App {
    fn install_game(&self, id: &str, parent: PathBuf) -> ResultOf {
        let offer = self.remote_offer(id)?;
        let game = offer.manifest.game().ok_or("Нет карточки игры")?;
        if game.platform != std::env::consts::OS {
            return Err("Игра для другой платформы".into());
        }
        plain(&parent)?;
        let parent = parent.canonicalize()?;
        if parent.starts_with(self.dir.canonicalize()?)
            || parent
                .components()
                .any(|c| c.as_os_str().eq_ignore_ascii_case(".yeet-parts"))
        {
            return Err("Выберите другую папку".into());
        }
        let folder = parent.join(format!("YEET-{}", &offer.id()[..16]));
        let mut db = self.library.db.lock().unwrap();
        let tx = db.transaction()?;
        tx.execute(
            "insert into jobs(id,body,folder,status,seed) values(?,?,?,'queued',0)",
            params![
                id,
                serde_json::to_string(&offer)?,
                folder.to_str().ok_or("Путь")?
            ],
        )
        .map_err(|_| "Эта версия уже в передачах")?;
        tx.execute("insert into game_installs(job) values(?)", [id])?;
        fs::create_dir(&folder)?;
        tx.commit()?;
        drop(db);
        self.library.wake.notify_one();
        self.changed.notify_one();
        Ok(())
    }
    pub fn game_action(
        &self,
        id: &str,
        action: &str,
        path: Option<String>,
        confirm: impl FnOnce(String) -> bool,
    ) -> ResultOf {
        if action == "install" {
            return self.install_game(id, path.ok_or("Выберите папку")?.into());
        }
        let _permit = self
            .library
            .scanning
            .try_acquire()
            .map_err(|_| "Уже идёт проверка")?;
        let (body,parent,trusted):(String,String,bool)=self.library.db.lock().unwrap().query_row(
            "select body,folder,trusted from jobs join game_installs on job=id where id=? and status='done'",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
        let offer: Offer = serde_json::from_str(&body)?;
        let m = &offer.manifest;
        offer.verify(&self.view.lock().unwrap().id, &m.author)?;
        let game = m.game().ok_or("Нет карточки игры")?;
        let parent = PathBuf::from(parent);
        if offer.id() != id
            || parent.canonicalize()? != parent
            || parent.starts_with(self.dir.canonicalize()?)
            || !parent.ends_with(format!("YEET-{}", &id[..16]))
        {
            return Err("Каталог установки изменился".into());
        }
        let root = safe_child(&parent, &m.name)?;
        if action == "remove" {
            if !confirm(format!(
                "Удалить {} {}? Изменённые и дополнительные файлы останутся на диске.",
                game.title, game.version
            )) {
                return Err("Отменено".into());
            }
            for entry in m.files.iter().rev() {
                let Ok(p) = safe_child(&root, &entry.path) else {
                    continue;
                };
                if let Some(h) = entry.hash {
                    if self.library.index_file(&p, entry.size, Some(h)).is_ok() {
                        fs::remove_file(p)?;
                    }
                } else {
                    let _ = fs::remove_dir(p);
                }
            }
            let _ = fs::remove_dir(parent.join(".yeet-parts"));
            let _ = fs::remove_dir(parent);
            let mut db = self.library.db.lock().unwrap();
            let tx = db.transaction()?;
            for sql in [
                "delete from seeds where id=?",
                "delete from game_installs where job=?",
                "delete from jobs where id=?",
            ] {
                tx.execute(sql, [id])?;
            }
            tx.commit()?;
            self.library.local_cache.lock().unwrap().take();
            self.changed.notify_one();
            return Ok(());
        }
        if action == "launch"
            && !trusted
            && !confirm(format!(
                "Запустить {} {}?\n{}\nАвтор устройства: {}\nИгра получит права вашего пользователя. Подпись подтверждает источник, но не безопасность кода. Запускайте только игры доверенных друзей.",
                game.title, game.version, game.executable, m.author
            ))
        {
            return Err("Запуск отменён".into());
        }
        if self.library.scan(&root)? != m.files {
            return Err("Состав игры изменился. Запуск заблокирован. Проверьте папку или переустановите игру.".into());
        }
        if action == "verify" {
            return Ok(());
        }
        if action != "launch" || game.platform != std::env::consts::OS {
            return Err("Неподдерживаемая платформа".into());
        }
        let exe = safe_child(&root, &game.executable)?;
        if !exe.canonicalize()?.starts_with(&root) {
            return Err("Неверный путь".into());
        }
        let mut magic = [0; 4];
        std::io::Read::read_exact(&mut fs::File::open(&exe)?, &mut magic)?;
        #[cfg(windows)]
        if &magic[..2] != b"MZ" {
            return Err("Ожидается программа Windows".into());
        }
        #[cfg(target_os = "macos")]
        {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            if !matches!(
                u32::from_be_bytes(magic),
                0xcffaedfe | 0xcafebabe | 0xcafebabf
            ) || plain(&exe)?.nlink() != 1
            {
                return Err("Ожидается Mach-O".into());
            }
            fs::set_permissions(&exe, fs::Permissions::from_mode(0o700))?;
        }
        let mut child = std::process::Command::new(&exe)
            .current_dir(exe.parent().ok_or("Путь")?)
            .env_remove("TAURI_SIGNING_PRIVATE_KEY")
            .env_remove("TAURI_SIGNING_PRIVATE_KEY_PASSWORD")
            .spawn()?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        self.library
            .db
            .lock()
            .unwrap()
            .execute("update game_installs set trusted=1 where job=?", [id])?;
        Ok(())
    }
}
