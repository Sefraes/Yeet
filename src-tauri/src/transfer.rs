mod accounts;
mod outbox;
pub use accounts::Form;
mod library;
mod network;
use iroh::{
    Endpoint, EndpointAddr, SecretKey, TransportAddr,
    endpoint::{Connection, presets},
};
pub(crate) use library::Item;
use network::{lan_hint, relay_hint};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    time::{Instant, timeout},
};
type ResultOf<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;
const PROTOCOL: &[u8] = b"yeet/file/2";
const WAIT: Duration = Duration::from_secs(120);
#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Job {
    #[serde(default)]
    finished: u64,
    #[serde(default)]
    received_path: Option<PathBuf>,
    #[serde(skip)]
    mode: Option<tokio::sync::watch::Sender<Mode>>,
    #[serde(skip)]
    marker: Option<Vec<u8>>,
    token: u64,
    peer: String,
    file: String,
    pub size: u64,
    incoming: bool,
    pub status: String,
    #[serde(default)]
    resumed: u64,
    done: u64,
    route: String,
    elapsed: f64,
    speed: f64,
    peak: f64,
    samples: Vec<f64>,
    message: String,
}
#[derive(Default, Serialize, Clone)]
pub struct View {
    pub account: accounts::Account,
    pub restrictions: BTreeMap<String, Vec<String>>,
    pub drive: serde_json::Value,
    pub received_message: u64,
    pub chat_revision: u64,
    pub upload_rate: u64,
    pub updating_blocked: bool,
    pub session_ready: bool,
    pub relay: &'static str,
    pub relay_only: bool,
    pub last_probe: &'static str,
    pub pending: Vec<outbox::Pending>,
    pub pictures: BTreeMap<String, String>,
    pub latest: BTreeMap<String, u64>,
    pub code: String,
    pub lan: String,
    pub online: BTreeMap<String, bool>,
    id: String,
    pub error: String,
    pub folder: String,
    contacts: BTreeMap<String, String>,
    active: Vec<Job>,
    history: Vec<Job>,
}
#[derive(Default, PartialEq, Clone, Copy)]
enum Mode {
    #[default]
    Run,
    Ask,
    Pause,
    Cancel,
}
pub struct App {
    pub installing: std::sync::atomic::AtomicBool,
    accounts: accounts::Accounts,
    outbox: outbox::Outbox,
    pub view: Mutex<View>,
    pub endpoint: OnceLock<Endpoint>,
    pub dir: PathBuf,
    library: library::Library,
    pub limit: std::sync::atomic::AtomicU64,
    social: Mutex<()>,
    wake: tokio::sync::Notify,
    hints: Mutex<BTreeMap<String, String>>,
    pub probes: tokio::sync::Semaphore,
    folder: PathBuf,
    pub changed: tokio::sync::Notify,
    incoming: Arc<tokio::sync::Semaphore>,
    rate: Mutex<Option<Instant>>,
    pub download_limit: std::sync::atomic::AtomicU64,
    download_rate: Mutex<Option<Instant>>,
}
fn valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 200
        && !name.ends_with(['.', ' '])
        && !name.chars().any(|c| {
            c.is_control()
                || "<>:/\\|?*\"".contains(c)
                || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        && {
            let stem = name.split('.').next().unwrap().trim().to_uppercase();
            !matches!(
                stem.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            ) && !["COM", "LPT"].iter().any(|prefix| {
                stem.strip_prefix(prefix)
                    .is_some_and(|s| s.chars().count() == 1 && "0123456789¹²³".contains(s))
            })
        }
}
impl App {
    fn contact_key(v: &View, id: &str) -> String {
        v.account
            .group(id)
            .map(|p| {
                if p.public_id.is_empty() {
                    format!("@{}", p.username)
                } else {
                    format!("user:{}", p.public_id)
                }
            })
            .unwrap_or_else(|| id.to_owned())
    }
    fn restricted(&self, id: &str, kind: &str) -> bool {
        let v = self.view.lock().unwrap();
        v.restrictions
            .get(&Self::contact_key(&v, id))
            .is_some_and(|x| x.iter().any(|k| k == kind))
    }
    pub fn permission(&self, id: &str, kind: String, allow: bool) -> ResultOf {
        self.friend(id)?;
        if !matches!(kind.as_str(), "chat" | "files") {
            return Err("Нет разрешения".into());
        }
        let mut v = self.view.lock().unwrap();
        let key = Self::contact_key(&v, id);
        let mut rules = v.restrictions.clone();
        let denied = rules.entry(key).or_default();
        denied.retain(|x| *x != kind);
        if !allow {
            denied.push(kind)
        }
        save(
            self.dir.join("restrictions.json"),
            &serde_json::to_vec(&rules)?,
        )?;
        v.restrictions = rules;
        self.changed.notify_one();
        Ok(())
    }
    pub fn received(&self, token: u64) -> Option<PathBuf> {
        let view = self.view.lock().unwrap();
        let job = view
            .history
            .iter()
            .find(|j| j.incoming && j.token == token && j.status == "done")?;
        let p = job.received_path.clone()?;
        (valid(&job.file)
            && p.is_absolute()
            && library::plain(&p).ok()?.is_file()
            && p.metadata().ok()?.len() == job.size)
            .then_some(p)
    }
    pub fn new(dir: PathBuf, folder: PathBuf) -> ResultOf<Arc<Self>> {
        fs::create_dir_all(&dir)?;
        let selected = fs::read(dir.join("downloads.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Option<PathBuf>>(&b).ok().flatten())
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| folder.clone());
        let accounts = accounts::Accounts::new()?;
        let mut view = View {
            restrictions: match fs::read(dir.join("restrictions.json")) {
                Ok(bytes) => serde_json::from_slice(&bytes)?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Default::default(),
                Err(e) => return Err(e.into()),
            },
            account: accounts::Account {
                configured: accounts.configured(),
                ..Default::default()
            },
            folder: selected.display().to_string(),
            contacts: match fs::read(dir.join("friends.json")) {
                Ok(b) => serde_json::from_slice(&b)?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Default::default(),
                Err(e) => return Err(e.into()),
            },
            history: fs::read(dir.join("history.json"))
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default(),
            ..Default::default()
        };
        fs::create_dir_all(dir.join("avatars"))?;
        fs::create_dir_all(dir.join("chats"))?;
        for id in view.contacts.keys().map(String::as_str).chain(["0"]) {
            if id != "0" && id.parse::<iroh::EndpointId>().is_err() {
                continue;
            }
            if let Ok(bytes) = fs::read(dir.join("avatars").join(format!("{id}.jpg"))) {
                view.pictures.insert(id.into(), digest(&bytes));
            }
            if let Ok(rows) = history(&dir, id) {
                if let Some(row) = rows.last() {
                    view.latest.insert(id.into(), row.key);
                }
            }
        }
        Ok(Arc::new(Self {
            installing: Default::default(),
            accounts,
            outbox: outbox::Outbox::open(&dir)?,
            view: Mutex::new(view),
            limit: Default::default(),
            social: Mutex::new(()),
            wake: Default::default(),
            hints: Mutex::new(
                fs::read(dir.join("routes.json"))
                    .ok()
                    .and_then(|b| serde_json::from_slice(&b).ok())
                    .unwrap_or_default(),
            ),
            probes: tokio::sync::Semaphore::new(1),
            endpoint: OnceLock::new(),
            library: library::Library::open(&dir)?,
            dir,
            folder,
            changed: Default::default(),
            incoming: Arc::new(tokio::sync::Semaphore::new(64)),
            rate: Default::default(),
            download_rate: Default::default(),
            download_limit: Default::default(),
        }))
    }
    pub fn set_folder(&self, choice: Option<PathBuf>) -> Result<(), String> {
        let path = choice.as_ref().unwrap_or(&self.folder);
        if choice.is_none() {
            fs::create_dir_all(path).map_err(|_| "Не удалось создать папку загрузок")?
        }
        if !path.is_absolute() || !path.is_dir() {
            return Err("Папка недоступна".into());
        }
        let real = path
            .canonicalize()
            .map_err(|_| "Не удалось открыть папку")?;
        if real.starts_with(self.dir.canonicalize().map_err(|_| "Ошибка профиля")?) {
            return Err("Выберите папку вне профиля Yeet".into());
        }
        let probe = tempfile::tempdir_in(path).map_err(|_| "Нет прав на запись в эту папку")?;
        let file = probe.path().join("test");
        #[cfg(windows)]
        let unsupported = "Для безопасного сохранения выберите папку на диске NTFS";
        fs::write(&file, b"").map_err(|_| "Не удалось записать файл")?;
        #[cfg(windows)]
        fs::write(
            format!("{}:Zone.Identifier", file.display()),
            b"[ZoneTransfer]\r\nZoneId=3\r\n",
        )
        .map_err(|_| unsupported)?;
        #[cfg(not(windows))]
        let unsupported = "Папка не поддерживает безопасное сохранение";
        fs::hard_link(file, probe.path().join("link")).map_err(|_| unsupported)?;
        let mut v = self.view.lock().unwrap();
        save(
            self.dir.join("downloads.json"),
            &serde_json::to_vec(&choice).map_err(|_| "Ошибка пути")?,
        )
        .map_err(|_| "Не удалось сохранить настройку")?;
        v.folder = path.display().to_string();
        self.changed.notify_one();
        Ok(())
    }
    pub fn contact(&self, id: String, name: Option<String>) -> Result<(), String> {
        let mut v = self.view.lock().unwrap();
        let (id, region) = match id.split_once('@') {
            Some((id, r)) if relay_hint(r).is_some() || lan_hint(r).is_some() => (id, Some(r)),
            Some(_) => return Err("Проверьте код связи".into()),
            None => (id.as_str(), None),
        };
        let key = id
            .parse::<iroh::EndpointId>()
            .map_err(|_| "Проверьте ID друга")?
            .to_string();
        if key == v.id {
            return Err("Это ваш ID".into());
        }
        if name
            .as_ref()
            .is_some_and(|n| n.trim().is_empty() || n.len() > 100)
        {
            return Err("Проверьте имя".into());
        }
        if v.account.group(&key).is_some() {
            return Err("Управляйте этим другом в списке друзей.".into());
        }
        let mut list = v.contacts.clone();
        let mut hints = self.hints.lock().unwrap();
        let mut updated = hints.clone();
        if let Some(r) = region {
            updated.insert(key.clone(), r.into());
        } else {
            updated.remove(&key);
        }
        save(
            self.dir.join("routes.json"),
            &serde_json::to_vec(&updated).unwrap(),
        )
        .map_err(|_| "Не удалось сохранить маршрут")?;
        *hints = updated;
        drop(hints);
        if let Some(n) = name {
            list.insert(key, n);
        } else {
            list.remove(&key);
        }
        save(
            self.dir.join("friends.json"),
            &serde_json::to_vec(
                &list
                    .iter()
                    .filter(|(id, _)| v.account.group(id).is_none())
                    .collect::<BTreeMap<_, _>>(),
            )
            .unwrap(),
        )
        .map_err(|_| "Ошибка сохранения")?;
        let revoked: Vec<_> = v
            .contacts
            .keys()
            .filter(|id| !list.contains_key(*id))
            .cloned()
            .collect();
        for id in &revoked {
            v.online.remove(id);
            for j in v.active.iter().filter(|j| j.peer == *id) {
                j.mode.as_ref().unwrap().send_replace(Mode::Cancel);
            }
        }
        v.contacts = list;
        drop(v);
        for id in revoked {
            self.outbox.revoke(&id);
            self.library.forget(&id).map_err(|e| e.to_string())?;
        }
        self.changed.notify_one();
        self.wake.notify_one();
        Ok(())
    }
    pub fn begin(&self, id: &str, file: String, size: u64, incoming: bool) -> Result<u64, String> {
        let mut v = self.view.lock().unwrap();
        if !v.contacts.contains_key(id) {
            return Err("Нет в друзьях".into());
        }
        if self.installing.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("Установка обновления".into());
        }
        if v.active.len() >= 8
            || v.active.iter().any(|j| {
                j.incoming == incoming && j.peer == id && j.file.eq_ignore_ascii_case(&file)
            })
        {
            return Err("Уже идёт передача".into());
        }
        if !valid(&file) || file.eq_ignore_ascii_case(".yeet-parts") {
            return Err("Недопустимое имя файла".into());
        }
        let token = rand::random::<u64>() >> 12;
        v.active.push(Job {
            mode: Some(tokio::sync::watch::channel(if incoming { Mode::Ask } else { Mode::Run }).0),
            token,
            peer: id.into(),
            file,
            size,
            incoming,
            status: if incoming { "ask" } else { "connect" }.into(),
            ..Default::default()
        });
        self.changed.notify_one();
        Ok(token)
    }
    pub fn action(&self, token: u64, cmd: String) {
        let mut v = self.view.lock().unwrap();
        if let Some(j) = v.active.iter_mut().find(|j| j.token == token) {
            let mode = match (cmd.as_str(), j.status.as_str()) {
                ("accept", "ask") => {
                    j.status = "transfer".into();
                    Mode::Run
                }
                ("pause", "transfer") => {
                    j.status = "paused".into();
                    Mode::Pause
                }
                ("resume", "paused") => {
                    j.status = "transfer".into();
                    Mode::Run
                }
                ("cancel", _) => Mode::Cancel,
                _ => return,
            };
            j.mode.as_ref().unwrap().send_replace(mode);
            self.changed.notify_one();
        }
    }
    fn mode(&self, token: u64) -> tokio::sync::watch::Receiver<Mode> {
        self.view
            .lock()
            .unwrap()
            .active
            .iter()
            .find(|j| j.token == token)
            .unwrap()
            .mode
            .as_ref()
            .unwrap()
            .subscribe()
    }
    pub async fn control(
        &self,
        token: u64,
        f: impl std::future::Future<Output = ResultOf<String>>,
    ) -> ResultOf<String> {
        let mut rx = self.mode(token);
        tokio::select! {biased;_ = rx.wait_for(|x|*x==Mode::Cancel)=>Err("Отменено".into()),result=f=>result}
    }
    pub fn end(&self, token: u64, result: ResultOf<String>) {
        let mut v = self.view.lock().unwrap();
        let index = v.active.iter().position(|j| j.token == token).unwrap();
        let mut j = v.active.remove(index);
        j.mode = None;
        self.changed.notify_one();
        j.finished = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        j.samples.clear();
        j.status = if result.is_ok() { "done" } else { "error" }.into();
        j.message = result.unwrap_or_else(|e| e.to_string());
        if j.status == "done" && v.drive["participate"] == true {
            let key = j
                .marker
                .as_deref()
                .map(digest)
                .unwrap_or_else(|| format!("{}-{}", j.token, j.finished));
            let _ = self.library.record_bytes(&key, j.incoming, j.size);
        }
        v.history.insert(0, j);
        v.history.truncate(50);
        let _ = fs::write(
            self.dir.join("history.json"),
            serde_json::to_vec(&v.history).unwrap(),
        );
    }
    pub fn update(&self, token: u64, f: impl FnOnce(&mut Job)) {
        f(self
            .view
            .lock()
            .unwrap()
            .active
            .iter_mut()
            .find(|j| j.token == token)
            .unwrap());
        self.changed.notify_one();
    }
    pub async fn probe(&self, id: &str, full: bool) -> ResultOf<(f64, f64, f64, String)> {
        if !self.view.lock().unwrap().contacts.contains_key(id) {
            return Err("Нет контакта".into());
        }
        let ep = self.endpoint.get().ok_or("Сеть недоступна")?;
        self.measure(ep, id.parse::<iroh::EndpointId>()?.into(), full)
            .await
    }
    async fn measure(
        &self,
        ep: &Endpoint,
        addr: EndpointAddr,
        full: bool,
    ) -> ResultOf<(f64, f64, f64, String)> {
        timeout(Duration::from_secs(if full { 50 } else { 30 }), async {
            let c = self.connect(ep, addr).await?;
            let (mut tx, mut rx) = c.open_bi().await?;
            let now = Instant::now();
            tx.write_all(&[0, 0, if full { 1 } else { 2 }]).await?;
            let kind = rx.read_u8().await?;
            if !full && kind == 2 {
                let id = c.remote_id().to_string();
                let known = self
                    .view
                    .lock()
                    .unwrap()
                    .pictures
                    .get(&id)
                    .cloned()
                    .unwrap_or_default();
                let known = format!("3:{known}");
                tx.write_all(&[known.len() as u8]).await?;
                tx.write_all(known.as_bytes()).await?;
                let bytes = rx.read_to_end(65537).await?;
                let flag = bytes.first().copied().unwrap_or_default();
                if flag >= 2 {
                    self.outbox.modern.lock().unwrap().insert(id.clone());
                } else {
                    self.outbox.modern.lock().unwrap().remove(&id);
                }
                if flag & 1 == 1
                    && !self
                        .dir
                        .join("avatars")
                        .join(format!("{id}.cloud"))
                        .exists()
                {
                    // A local avatar cache failure must not mark an authenticated peer offline.
                    let _ = self.picture(&id, &bytes[1..]);
                }
            }
            let ms = now.elapsed().as_secs_f64() * 1000.;
            let (mut up, mut down) = (0., 0.);
            if full {
                let mut block = vec![0; 2097152];
                let t = Instant::now();
                tx.write_all(&block).await?;
                rx.read_u8().await?;
                up = block.len() as f64 / t.elapsed().as_secs_f64();
                let t = Instant::now();
                rx.read_exact(&mut block).await?;
                down = block.len() as f64 / t.elapsed().as_secs_f64();
            }
            let route = c
                .paths()
                .iter()
                .find(|p| p.is_selected())
                .map(|p| {
                    if matches!(p.remote_addr(), TransportAddr::Ip(_)) {
                        "P2P"
                    } else {
                        "Relay"
                    }
                })
                .unwrap_or("—");
            Ok((ms, up, down, route.into()))
        })
        .await?
    }
    async fn throttle(&self, bytes: usize) {
        Self::pace(
            &self.rate,
            self.limit.load(std::sync::atomic::Ordering::Relaxed),
            bytes,
        )
        .await;
    }
    async fn throttle_download(&self, bytes: usize) {
        Self::pace(
            &self.download_rate,
            self.download_limit
                .load(std::sync::atomic::Ordering::Relaxed),
            bytes,
        )
        .await;
    }
    async fn pace(rate: &Mutex<Option<Instant>>, cap: u64, bytes: usize) {
        if cap == 0 {
            return;
        }
        let deadline = {
            let mut next = rate.lock().unwrap();
            let now = Instant::now();
            let end =
                next.unwrap_or(now).max(now) + Duration::from_secs_f64(bytes as f64 / cap as f64);
            *next = Some(end);
            end
        };
        tokio::time::sleep_until(deadline).await;
    }
    pub async fn send(
        &self,
        token: u64,
        ep: Endpoint,
        addr: EndpointAddr,
        path: PathBuf,
    ) -> ResultOf<String> {
        let mut file = tokio::fs::File::open(path).await?;
        let conn = self.connect(&ep, addr).await?;
        let (mut tx, mut rx) = conn.open_bi().await?;
        let (name, size, marker) = {
            let v = self.view.lock().unwrap();
            let j = v.active.iter().find(|j| j.token == token).unwrap();
            (j.file.clone(), j.size, j.marker.clone())
        };
        let n = name.len() as u16 | if marker.is_some() { 0x8000 } else { 0 };
        tx.write_all(&n.to_be_bytes()).await?;
        if let Some(marker) = &marker {
            tx.write_all(marker).await?;
        }
        tx.write_all(name.as_bytes()).await?;
        tx.write_all(&size.to_be_bytes()).await?;
        self.update(token, |j| j.status = "wait".into());
        let mut reply = [0];
        timeout(WAIT, rx.read_exact(&mut reply))
            .await
            .map_err(|_| "Нет ответа от получателя")??;
        if reply[0] == 2 && marker.is_some() {
            return Ok("Доставлено".into());
        }
        if reply[0] != 1 {
            return Err("Отклонено".into());
        }
        self.update(token, |j| j.status = "transfer".into());
        let mut meter = Meter::new(size);
        let offset = timeout(WAIT, rx.read_u64()).await??;
        if offset > size {
            return Err("Неверное смещение".into());
        }
        let mut expected = [0; 32];
        timeout(WAIT, rx.read_exact(&mut expected)).await??;
        let digest = meter.prefix(&mut file, offset).await?;
        let resume = digest == expected;
        tx.write_all(&[resume as u8]).await?;
        if !resume {
            file.rewind().await?;
            meter = Meter::new(size)
        }
        self.update(token, |j| {
            j.resumed = meter.done;
            j.done = meter.done
        });
        let mut mode = self.mode(token);
        while meter.done < size {
            timeout(WAIT, mode.wait_for(|m| *m != Mode::Pause)).await??;
            let chunk = meter.chunk();
            file.read_exact(chunk).await?;
            let cap = self.limit.load(std::sync::atomic::Ordering::Relaxed);
            if cap == 0 {
                timeout(WAIT, tx.write_all(chunk)).await??;
            } else {
                for part in chunk.chunks(32768) {
                    self.throttle(part.len()).await;
                    timeout(WAIT, tx.write_all(part)).await??;
                }
            }
            meter.tick(self, token, &conn);
        }
        let digest = meter.hash.finalize();
        if marker.as_ref().is_some_and(|m| m[16..] != digest[..]) {
            return Err("Файл изменился".into());
        }
        tx.write_all(&digest).await?;
        tx.finish()?;
        timeout(WAIT, rx.read_exact(&mut reply))
            .await
            .map_err(|_| "Нет ответа от получателя")??;
        if reply[0] != 2 {
            return Err("Ошибка приёма".into());
        }
        Ok("Доставлено".into())
    }
    async fn receive(&self, conn: Connection, id: String) -> ResultOf {
        let (mut tx, mut rx) = timeout(Duration::from_secs(10), conn.accept_bi()).await??;
        let n = timeout(Duration::from_secs(10), rx.read_u16()).await??;
        if n == 0 {
            let kind = timeout(Duration::from_secs(5), rx.read_u8()).await??;
            if (2..=5).contains(&kind) {
                return timeout(Duration::from_secs(12), async {
                    if kind == 2 {
                        tx.write_all(&[2]).await?;
                        let mut known = vec![0; rx.read_u8().await? as usize];
                        rx.read_exact(&mut known).await?;
                        let photo = self
                            .photo("0")
                            .ok()
                            .filter(|v| v.len() <= 65536)
                            .unwrap_or_default();
                        let hash = if photo.is_empty() {
                            String::new()
                        } else {
                            digest(&photo)
                        };
                        let flag = if known.starts_with(b"3:") { 2 } else { 0 };
                        if hash.as_bytes() == known.strip_prefix(b"3:").unwrap_or(&known) {
                            tx.write_all(&[flag]).await?
                        } else {
                            tx.write_all(&[flag + 1]).await?;
                            tx.write_all(&photo).await?
                        }
                    } else if self.restricted(&id, "chat") {
                        tx.write_all(&[0]).await?;
                    } else if kind == 5 {
                        let bytes = rx.read_to_end(4000).await?;
                        if bytes.len() % 8 != 0 {
                            return Err("Некорректная квитанция".into());
                        }
                        let keys = bytes
                            .chunks_exact(8)
                            .map(|p| u64::from_be_bytes(p.try_into().unwrap()))
                            .collect::<Vec<_>>();
                        self.confirm(&id, &keys, true, true)?;
                        tx.write_all(&[5]).await?;
                    } else {
                        let key = if kind == 4 {
                            rx.read_u64().await?
                        } else {
                            rand::random::<u32>() as u64
                        };
                        if kind == 4 && !(1 << 32..1 << 53).contains(&key) {
                            return Err("ID сообщения".into());
                        }
                        let text = String::from_utf8(rx.read_to_end(8192).await?)?;
                        self.record(&id, text, false, key, kind == 4)?;
                        tx.write_all(&[kind]).await?;
                    }
                    tx.finish()?;
                    let _ = tx.stopped().await;
                    Ok(())
                })
                .await?;
            }
            let full = kind == 1;
            let _permit = if full {
                Some(self.probes.try_acquire()?)
            } else {
                None
            };
            timeout(Duration::from_secs(30), async {
                tx.write_all(&[1]).await?;
                if full {
                    let mut block = vec![0; 2097152];
                    rx.read_exact(&mut block).await?;
                    tx.write_all(&[1]).await?;
                    tx.write_all(&block).await?;
                }
                tx.finish()?;
                let _ = tx.stopped().await;
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
            })
            .await??;
            return Ok(());
        }
        let marker = if n & 0x8000 != 0 {
            let mut raw = [0; 48];
            timeout(Duration::from_secs(8), rx.read_exact(&mut raw)).await??;
            Some(raw)
        } else {
            None
        };
        let n = n & 0x7fff;
        let (name, size) = timeout(Duration::from_secs(10), async {
            if n > 200 {
                return Err::<_, Box<dyn std::error::Error + Send + Sync>>(
                    "Имя слишком длинное".into(),
                );
            }
            let mut b = vec![0; n as usize];
            rx.read_exact(&mut b).await?;
            Ok((String::from_utf8(b)?, rx.read_u64().await?))
        })
        .await??;
        let folder = PathBuf::from(&self.view.lock().unwrap().folder);
        let path = folder.to_string_lossy();
        let tag = marker.map(|m| format!("{}:{size}:{name}", digest(&m)));
        if self.restricted(&id, "files") {
            tx.write_all(&[0]).await?;
            tx.finish()?;
            let _ = timeout(Duration::from_secs(3), tx.stopped()).await;
            return Ok(());
        }
        let consent = match tag.as_ref() {
            Some(t) => self.outbox.receipt(&id, t, &path)?,
            None => None,
        };
        if matches!(consent.as_deref(), Some("done" | "declined")) {
            tx.write_all(&[if consent.as_deref() == Some("done") {
                2
            } else {
                0
            }])
            .await?;
            tx.finish()?;
            let _ = timeout(Duration::from_secs(3), tx.stopped()).await;
            return Ok(());
        }
        let token = self.begin(&id, name.clone(), size, true)?;
        if consent.as_deref() == Some("accepted") {
            self.action(token, "accept".into())
        }
        let receive = async {
            let mut mode = self.mode(token);
            tokio::select! {r=timeout(Duration::from_secs(110),mode.wait_for(|x|*x==Mode::Run))=>{r??;},_=conn.closed()=>return Err("Соединение закрыто".into())}
            if folder == self.folder {
                fs::create_dir_all(&folder)?
            } else if !folder.is_dir() {
                return Err("Папка загрузок недоступна".into());
            }
            if let Some(t) = &tag {
                self.outbox.remember(&id, t, &path, "accepted")?;
            }
            let dest = folder.join(&name);
            if dest.exists() {
                return Err("Такой файл уже существует".into());
            }
            let key = Sha256::digest(format!("{id}:{size}:{name}").as_bytes());
            let parts = folder.join(".yeet-parts");
            fs::create_dir_all(&parts)?;
            library::plain(&parts)?;
            let partial = parts.join(format!("{key:x}.part"));
            if partial.try_exists()? {
                library::plain(&partial)?;
            }
            let mut out = tokio::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(&partial)
                .await?;
            let offset = out.metadata().await?.len().min(size);
            tx.write_all(&[1]).await?;
            let mut meter = Meter::new(size);
            let digest = meter.prefix(&mut out, offset).await?;
            tx.write_all(&offset.to_be_bytes()).await?;
            tx.write_all(&digest).await?;
            if timeout(WAIT, rx.read_u8()).await?? != 1 {
                meter = Meter::new(size);
                out.rewind().await?;
            }
            out.set_len(meter.done).await?;
            self.update(token, |j| {
                j.resumed = meter.done;
                j.done = meter.done
            });
            while meter.done < size {
                timeout(WAIT, mode.wait_for(|x| *x != Mode::Pause)).await??;
                let chunk = meter.chunk();
                self.throttle_download(chunk.len()).await;
                timeout(WAIT, rx.read_exact(chunk)).await??;
                out.write_all(chunk).await?;
                meter.tick(self, token, &conn);
            }
            let mut digest = [0; 32];
            timeout(WAIT, rx.read_exact(&mut digest)).await??;
            if digest[..] != meter.hash.finalize()[..]
                || marker.is_some_and(|m| m[16..] != digest[..])
            {
                return Err("Не совпадает SHA-256".into());
            }
            out.flush().await?;
            drop(out);
            #[cfg(windows)]
            fs::write(
                format!("{}:Zone.Identifier", partial.display()),
                b"[ZoneTransfer]\r\nZoneId=3\r\n",
            )?;
            fs::hard_link(&partial, &dest)?;
            self.update(token, |j| {
                j.received_path = Some(dest);
                j.marker = marker.map(|m| m.to_vec());
            });
            let _ = fs::remove_file(partial);
            Ok("Получено · SHA-256 совпадает".into())
        };
        let result = self.control(token, receive).await;
        let ok = result.is_ok();
        let cancelled = *self.mode(token).borrow() == Mode::Cancel;
        if let Some(t) = &tag {
            if ok || cancelled {
                let _ = self
                    .outbox
                    .remember(&id, t, &path, if ok { "done" } else { "declined" });
            }
        }
        self.end(token, result);
        tx.write_all(&[if ok { 2 } else { 0 }]).await?;
        tx.finish()?;
        let _ = timeout(Duration::from_secs(3), tx.stopped()).await;
        Ok(())
    }
}
struct Meter {
    start: Instant,
    last: Instant,
    prev: u64,
    done: u64,
    size: u64,
    buf: Vec<u8>,
    hash: Sha256,
}
impl Meter {
    fn new(size: u64) -> Self {
        Self {
            start: Instant::now(),
            last: Instant::now(),
            prev: 0,
            done: 0,
            size,
            buf: vec![0; 524288],
            hash: Sha256::new(),
        }
    }
    async fn prefix(&mut self, file: &mut tokio::fs::File, offset: u64) -> ResultOf<[u8; 32]> {
        while self.done < offset {
            let n = (offset - self.done).min(self.buf.len() as u64) as usize;
            file.read_exact(&mut self.buf[..n]).await?;
            self.hash.update(&self.buf[..n]);
            self.done += n as u64;
        }
        self.prev = self.done;
        self.start = Instant::now();
        self.last = self.start;
        Ok(self.hash.clone().finalize().into())
    }
    fn chunk(&mut self) -> &mut [u8] {
        let n = (self.size - self.done).min(self.buf.len() as u64) as usize;
        &mut self.buf[..n]
    }
    fn tick(&mut self, app: &App, token: u64, conn: &Connection) {
        let n = (self.size - self.done).min(self.buf.len() as u64) as usize;
        self.hash.update(&self.buf[..n]);
        self.done += n as u64;
        let secs = self.last.elapsed().as_secs_f64();
        if secs < 0.35 && self.done != self.size {
            return;
        }
        app.update(token, |j| {
            j.done = self.done;
            j.elapsed = self.start.elapsed().as_secs_f64();
            j.speed = (self.done - self.prev) as f64 / secs.max(0.001);
            j.peak = j.peak.max(j.speed);
            j.samples.push(j.speed);
            if j.samples.len() > 90 {
                j.samples.remove(0);
            }
            j.route = conn
                .paths()
                .iter()
                .find(|p| p.is_selected())
                .map(|p| {
                    if matches!(p.remote_addr(), TransportAddr::Ip(_)) {
                        "P2P"
                    } else {
                        "Relay"
                    }
                })
                .unwrap_or("—")
                .into();
        });
        self.prev = self.done;
        self.last = Instant::now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn paired_transfer() -> ResultOf {
        let root = tempfile::tempdir()?;
        let a = App::new(root.path().join("a"), root.path().join("a/files"))?;
        let b = App::new(root.path().join("b"), root.path().join("default-downloads"))?;
        let custom = root.path().join("Мои загрузки");
        fs::create_dir(&custom)?;
        b.set_folder(Some(custom.clone()))?;
        let b = App::new(b.dir.clone(), b.folder.clone())?;
        assert_eq!(PathBuf::from(&b.view.lock().unwrap().folder), custom);
        assert!(b.set_folder(Some(b.dir.clone())).is_err());
        let ea = Endpoint::bind(presets::Minimal).await?;
        let eb = Endpoint::builder(presets::Minimal)
            .alpns(vec![PROTOCOL.to_vec()])
            .bind()
            .await?;
        let addr = EndpointAddr::new(eb.id()).with_ip_addr(
            eb.bound_sockets()
                .into_iter()
                .find(|x| x.is_ipv4())
                .map(|x| std::net::SocketAddr::from(([127, 0, 0, 1], x.port())))
                .unwrap(),
        );
        let id = eb.id().to_string();
        let file = root.path().join("example.bin");
        let data = vec![42u8; 16_777_217];
        fs::write(&file, &data)?;
        let server = b.clone();
        let listen = tokio::spawn(async move { server.listen(eb).await });
        a.contact(format!("{id}@lan-192.168.10.1:51001"), Some("Bob".into()))?;
        assert_eq!(
            a.route(EndpointAddr::new(addr.id))
                .ip_addrs()
                .next()
                .unwrap()
                .to_string(),
            "192.168.10.1:51001"
        );
        a.contact(id.clone(), Some("Bob".into()))?;
        assert!(a.route(EndpointAddr::new(addr.id)).is_empty());
        for phase in 0..6 {
            if phase == 1 {
                b.contact(ea.id().to_string(), Some("Alice".into()))?;
            }
            if phase == 2 {
                for _ in 0..2 {
                    a.deliver(&ea, addr.clone(), &id, "Привет!".into(), 1 << 40)
                        .await?;
                }
                assert_eq!(b.messages(&ea.id().to_string())?.len(), 1);
                assert!(!a.messages(&id)?[0].unconfirmed);
                assert_eq!(b.messages(&ea.id().to_string())?[0].text, "Привет!");
                assert!(a.messages(&id)?[0].mine);
                let jpeg = include_bytes!("avatar-test.jpg");
                b.picture("0", jpeg)?;
                a.measure(&ea, addr.clone(), false).await?;
                assert_eq!(a.photo(&id)?, jpeg);
                a.measure(&ea, addr.clone(), false).await?;
                assert_eq!(a.photo(&id)?, jpeg);
                b.picture("0", &[])?;
                a.measure(&ea, addr.clone(), false).await?;
                assert!(a.photo(&id)?.is_empty());
                let (_, up, down, _) = a.measure(&ea, addr.clone(), true).await?;
                assert!(up > 0. && down > 0.);
                a.limit.store(2097152, std::sync::atomic::Ordering::Relaxed);
            } else {
                a.limit.store(0, std::sync::atomic::Ordering::Relaxed);
            }
            let start = Instant::now();
            let token = a.begin(&id, "example.bin".into(), data.len() as u64, false)?;
            let client = a.clone();
            let future = client.control(
                token,
                client.send(token, ea.clone(), addr.clone(), file.clone()),
            );
            let decision = async {
                if phase == 0 {
                    return;
                }
                loop {
                    let token = b.view.lock().unwrap().active.first().map(|j| j.token);
                    if let Some(t) = token {
                        b.action(t, if phase == 1 { "cancel" } else { "accept" }.into());
                        if phase == 2 {
                            loop {
                                let j = a.view.lock().unwrap().active.first().cloned().unwrap();
                                if j.done >= 1048576 {
                                    a.action(j.token, "cancel".into());
                                    break;
                                }
                                tokio::time::sleep(Duration::from_millis(10)).await;
                            }
                        }
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            };
            let (result, _) = timeout(Duration::from_secs(12), async {
                tokio::join!(future, decision)
            })
            .await?;
            assert_eq!(
                result.is_ok(),
                matches!(phase, 3 | 4),
                "phase {phase}: {result:?}"
            );
            a.end(token, result);
            let dest = custom.join("example.bin");
            if phase == 2 {
                assert!(start.elapsed().as_secs_f64() >= 0.45);
                timeout(Duration::from_secs(5), async {
                    while !b.view.lock().unwrap().active.is_empty() {
                        tokio::time::sleep(Duration::from_millis(20)).await
                    }
                })
                .await?;
            }
            if phase == 3 {
                assert!(b.view.lock().unwrap().history[0].resumed > 0);
                assert_eq!(fs::read(&dest)?, data);
                fs::remove_file(dest)?;
                continue;
            }
            if phase < 3 {
                assert!(!dest.exists())
            } else if phase == 4 {
                println!("16 MiB: {:?}", start.elapsed());
                assert_eq!(fs::read(&dest)?, data);
                fs::write(dest, b"keep")?
            } else {
                assert_eq!(fs::read(dest)?, b"keep")
            }
        }
        b.set_folder(None)?;
        let reset = App::new(b.dir.clone(), b.folder.clone())?;
        assert_eq!(PathBuf::from(&reset.view.lock().unwrap().folder), b.folder);
        assert!(custom.join("example.bin").exists());
        listen.abort();
        Ok(())
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Message {
    key: u64,
    #[serde(default)]
    read: bool,
    #[serde(default)]
    unconfirmed: bool,
    #[serde(default)]
    receipt: bool,
    #[serde(default, skip_deserializing)]
    peer: String,
    mine: bool,
    text: String,
    time: u64,
}
fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn history(dir: &std::path::Path, id: &str) -> ResultOf<Vec<Message>> {
    let path = dir.join("chats").join(format!("{id}.json"));
    if !path.exists() {
        return Ok(vec![]);
    }
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
fn save(path: PathBuf, bytes: &[u8]) -> ResultOf {
    use std::io::Write;
    let mut f = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    f.write_all(bytes)?;
    f.persist(path)?;
    Ok(())
}
impl App {
    fn friend(&self, id: &str) -> ResultOf {
        if !self.view.lock().unwrap().contacts.contains_key(id)
            || id.parse::<iroh::EndpointId>().is_err()
        {
            return Err("Нет контакта".into());
        }
        Ok(())
    }
    pub fn photo(&self, id: &str) -> ResultOf<Vec<u8>> {
        if id != "0" {
            self.friend(id)?
        }
        let path = self.dir.join("avatars").join(format!("{id}.jpg"));
        if !path.exists() {
            return Ok(vec![]);
        }
        Ok(fs::read(path)?)
    }
    pub fn picture(&self, id: &str, data: &[u8]) -> ResultOf {
        if id != "0" {
            self.friend(id)?
        }
        let _guard = self.social.lock().unwrap();
        let path = self.dir.join("avatars").join(format!("{id}.jpg"));
        if data.is_empty() {
            if path.exists() {
                fs::remove_file(path)?
            }
            self.view.lock().unwrap().pictures.remove(id);
        } else {
            if data.len() > 65536 {
                return Err("Слишком большой аватар".into());
            }
            let mut decoder = jpeg_decoder::Decoder::new(data);
            decoder.read_info()?;
            let info = decoder.info().ok_or("JPEG")?;
            if (info.width, info.height) != (120, 120) {
                return Err("Размер аватара".into());
            }
            decoder.decode()?;
            save(path, data)?;
            self.view
                .lock()
                .unwrap()
                .pictures
                .insert(id.into(), digest(data));
        }
        self.changed.notify_one();
        Ok(())
    }
    pub fn messages(&self, id: &str) -> ResultOf<Vec<Message>> {
        self.friend(id)?;
        history(&self.dir, id)
    }
    fn record(&self, id: &str, text: String, mine: bool, key: u64, receipt: bool) -> ResultOf {
        if text.trim().is_empty() || text.len() > 8192 {
            return Err("Длина сообщения".into());
        }
        let _guard = self.social.lock().unwrap();
        let mut rows = self.messages(id)?;
        if let Some(old) = rows.iter().find(|m| m.key == key && m.mine == mine) {
            if old.text != text {
                return Err("Повтор ID".into());
            }
            return Ok(());
        }
        rows.push(Message {
            read: false,
            receipt,
            unconfirmed: mine,
            peer: String::new(),
            key,
            text,
            mine,
            time: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_secs(),
        });
        if rows.len() > 500 {
            rows.remove(0);
        }
        save(
            self.dir.join("chats").join(format!("{id}.json")),
            &serde_json::to_vec(&rows)?,
        )?;
        let mut v = self.view.lock().unwrap();
        v.latest.insert(id.into(), key);
        if !mine {
            v.received_message = key;
        }
        if !mine {
            v.online.insert(id.into(), true);
        }
        self.changed.notify_one();
        Ok(())
    }
    fn confirm(&self, id: &str, keys: &[u64], mine: bool, read: bool) -> ResultOf {
        let _guard = self.social.lock().unwrap();
        let mut rows = self.messages(id)?;
        let mut dirty = false;
        for m in &mut rows {
            if m.mine == mine
                && m.receipt
                && keys.contains(&m.key)
                && (m.unconfirmed || read && !m.read)
            {
                m.unconfirmed = false;
                m.read |= read;
                dirty = true;
            }
        }
        if dirty {
            save(
                self.dir.join("chats").join(format!("{id}.json")),
                &serde_json::to_vec(&rows)?,
            )?;
            self.view.lock().unwrap().chat_revision += 1;
            self.changed.notify_one();
        }
        Ok(())
    }
    pub async fn mark_read(&self, id: String, keys: Vec<u64>) -> ResultOf {
        let keys: Vec<_> = self
            .messages(&id)?
            .iter()
            .filter(|m| !m.mine && m.receipt && !m.read && keys.contains(&m.key))
            .map(|m| m.key)
            .collect();
        if keys.is_empty() || self.restricted(&id, "chat") {
            return Ok(());
        }
        timeout(Duration::from_secs(15), async {
            let conn = self
                .connect(
                    self.endpoint.get().ok_or("Сеть")?,
                    id.parse::<iroh::EndpointId>()?.into(),
                )
                .await?;
            let (mut tx, mut rx) = conn.open_bi().await?;
            tx.write_all(&[0, 0, 5]).await?;
            for key in &keys {
                tx.write_all(&key.to_be_bytes()).await?;
            }
            tx.finish()?;
            if rx.read_u8().await? != 5 {
                return Err("Нет подтверждения".into());
            }
            self.confirm(&id, &keys, false, true)
        })
        .await?
    }
    pub fn conversation(&self, id: &str) -> ResultOf<Vec<Message>> {
        let ids = self
            .view
            .lock()
            .unwrap()
            .account
            .group(id)
            .map(|p| p.devices.clone())
            .unwrap_or_else(|| vec![id.to_string()]);
        let mut rows = vec![];
        for peer in ids {
            rows.extend(self.messages(&peer)?.into_iter().map(|mut m| {
                m.peer = peer.clone();
                m
            }));
        }
        rows.sort_by_key(|r| r.time);
        Ok(rows)
    }
    pub async fn chat(&self, id: String, text: String, key: u64, retry: bool) -> ResultOf {
        if !(1 << 32..1 << 53).contains(&key) {
            return Err("ID сообщения".into());
        }
        let id = if retry { id } else { self.preferred(&id) };
        self.friend(&id)?;
        let addr = id.parse::<iroh::EndpointId>()?.into();
        self.deliver(self.endpoint.get().ok_or("Сеть")?, addr, &id, text, key)
            .await
    }
    async fn deliver(
        &self,
        ep: &Endpoint,
        addr: EndpointAddr,
        id: &str,
        text: String,
        key: u64,
    ) -> ResultOf {
        self.record(id, text.clone(), true, key, true)?;
        timeout(Duration::from_secs(32), async {
            let c = self.connect(ep, addr.clone()).await?;
            let (mut tx, mut rx) = c.open_bi().await?;
            tx.write_all(&[0, 0, 4]).await?;
            tx.write_all(&key.to_be_bytes()).await?;
            tx.write_all(text.as_bytes()).await?;
            tx.finish()?;
            let ack = rx.read_u8().await?;
            if ack == 0 {
                return Err("Друг ограничил приём сообщений".into());
            }
            if ack == 1 {
                // Older peers explicitly answer unknown frame types as probes.
                // Never fall back on timeout: the packet may already be stored.
                let legacy = self.connect(ep, addr).await?;
                let (mut tx, mut rx) = legacy.open_bi().await?;
                tx.write_all(&[0, 0, 3]).await?;
                tx.write_all(text.as_bytes()).await?;
                tx.finish()?;
                if rx.read_u8().await? != 3 {
                    return Err("Нет подтверждения доставки".into());
                }
            } else if ack != 4 {
                return Err("Обновите Yeet".into());
            }
            self.confirm(id, &[key], true, false)
        })
        .await?
    }
}

#[test]
fn independent_controls() {
    let root = tempfile::tempdir().unwrap();
    let app = App::new(root.path().join("profile"), root.path().join("files")).unwrap();
    let id = SecretKey::from_bytes(&[9; 32]).public().to_string();
    app.contact(id.clone(), Some("Friend".into())).unwrap();
    let a = app.begin(&id, "one.txt".into(), 10, true).unwrap();
    let b = app.begin(&id, "two.txt".into(), 20, true).unwrap();
    app.action(a, "accept".into());
    app.action(b, "cancel".into());
    assert!(*app.mode(a).borrow() == Mode::Run);
    assert!(*app.mode(b).borrow() == Mode::Cancel);
    app.end(b, Err("cancelled".into()));
    assert_eq!(app.view.lock().unwrap().active[0].token, a);
    app.contact(id, None).unwrap();
    assert!(*app.mode(a).borrow() == Mode::Cancel);
}
