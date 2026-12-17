use iroh::{
    Endpoint, EndpointAddr, SecretKey, TransportAddr,
    endpoint::{Connection, presets},
};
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
    pub pictures: BTreeMap<String, String>,
    pub latest: BTreeMap<String, u64>,
    pub code: String,
    pub lan: String,
    pub online: BTreeMap<String, bool>,
    id: String,
    pub error: String,
    pub folder: String,
    contacts: BTreeMap<String, String>,
    active: Option<Job>,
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
    pub view: Mutex<View>,
    pub endpoint: OnceLock<Endpoint>,
    pub dir: PathBuf,
    pub limit: std::sync::atomic::AtomicU64,
    social: Mutex<()>,
    wake: tokio::sync::Notify,
    hints: Mutex<BTreeMap<String, String>>,
    pub probes: tokio::sync::Semaphore,
    folder: PathBuf,
    mode: tokio::sync::watch::Sender<Mode>,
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
    pub fn new(dir: PathBuf, folder: PathBuf) -> ResultOf<Arc<Self>> {
        fs::create_dir_all(&dir)?;
        let selected = fs::read(dir.join("downloads.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Option<PathBuf>>(&b).ok().flatten())
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| folder.clone());
        let mut view = View {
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
            dir,
            folder,
            mode: tokio::sync::watch::channel(Mode::Run).0,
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
        Ok(())
    }
    pub fn lan_code(&self) -> String {
        let Some(ep) = self.endpoint.get() else {
            return String::new();
        };
        let addr = ep.addr();
        for ip in addr.ip_addrs() {
            if let std::net::SocketAddr::V4(v4) = ip {
                if v4.ip().is_private() {
                    return format!("{}@lan-{}", ep.id(), v4);
                }
            }
        }
        String::new()
    }
    pub fn code(&self) -> String {
        let Some(ep) = self.endpoint.get() else {
            return String::new();
        };
        let addr = ep.addr();
        for relay in addr.relay_urls() {
            let region = relay
                .to_string()
                .trim_start_matches("https://")
                .split('.')
                .next()
                .unwrap()
                .to_string();
            if relay_hint(&region).is_some() {
                return format!("{}@{}", ep.id(), region);
            }
        }
        String::new()
    }
    fn route(&self, addr: EndpointAddr) -> EndpointAddr {
        if !addr.is_empty() {
            return addr;
        }
        let hints = self.hints.lock().unwrap();
        if let Some(ip) = hints.get(&addr.id.to_string()).and_then(|s| lan_hint(s)) {
            return addr.with_ip_addr(ip.into());
        }
        if let Some(url) = hints.get(&addr.id.to_string()).and_then(|r| relay_hint(r)) {
            return addr.with_relay_url(url);
        }
        drop(hints);
        addr
    }
    async fn connect(&self, ep: &Endpoint, addr: EndpointAddr) -> ResultOf<Connection> {
        let addr = self.route(addr);
        let key = addr.id;
        let first = timeout(Duration::from_secs(5), ep.connect(addr, PROTOCOL)).await;
        if let Ok(Ok(conn)) = first {
            return Ok(conn);
        }
        let local = ep.addr();
        let relay = local
            .relay_urls()
            .next()
            .ok_or("Нет связи с ретранслятором Yeet")?;
        timeout(
            Duration::from_secs(8),
            ep.connect(
                EndpointAddr::new(key).with_relay_url(relay.clone()),
                PROTOCOL,
            ),
        )
        .await
        .map_err(|_| "Друг не ответил. Обменяйтесь кодами связи")?
        .map_err(|_| "Устройство недоступно. Проверьте код связи".into())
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
        fs::write(
            self.dir.join("friends.json"),
            serde_json::to_vec(&list).unwrap(),
        )
        .map_err(|_| "Ошибка сохранения")?;
        v.contacts = list;
        self.wake.notify_one();
        Ok(())
    }
    pub async fn start(self: &Arc<Self>) -> ResultOf {
        let file = self.dir.join("identity.key");
        if !file.exists() {
            use std::io::Write;
            fs::File::create_new(&file)?.write_all(&rand::random::<[u8; 32]>())?
        }
        let key = SecretKey::from_bytes(&fs::read(file)?.try_into().map_err(|_| "Неверный ключ")?);
        let ep = Endpoint::builder(presets::N0)
            .secret_key(key)
            .alpns(vec![PROTOCOL.to_vec()])
            .bind()
            .await?;
        self.endpoint.set(ep.clone()).ok();
        self.view.lock().unwrap().id = ep.id().to_string();
        let app = self.clone();
        tokio::spawn(async move {
            loop {
                let ids: Vec<_> = app.view.lock().unwrap().contacts.keys().cloned().collect();
                for group in ids.chunks(8) {
                    let mut tasks = tokio::task::JoinSet::new();
                    for id in group.iter().cloned() {
                        let app = app.clone();
                        tasks.spawn(async move {
                            let ok = app.probe(&id, false).await.is_ok();
                            app.view.lock().unwrap().online.insert(id, ok);
                        });
                    }
                    while tasks.join_next().await.is_some() {}
                }
                tokio::select! {_=tokio::time::sleep(Duration::from_secs(22))=>{},_=app.wake.notified()=>{}}
            }
        });
        self.listen(ep).await;
        Ok(())
    }
    async fn listen(self: &Arc<Self>, ep: Endpoint) {
        while let Some(incoming) = ep.accept().await {
            let app = self.clone();
            tokio::spawn(async move {
                if let Ok(Ok(conn)) =
                    timeout(Duration::from_secs(15), async { incoming.await }).await
                {
                    let id = conn.remote_id().to_string();
                    if !app.view.lock().unwrap().contacts.contains_key(&id) {
                        return;
                    }
                    let _ = app.receive(conn, id).await;
                }
            });
        }
    }
    pub fn begin(&self, id: &str, file: String, size: u64, incoming: bool) -> Result<(), String> {
        let mut v = self.view.lock().unwrap();
        if !v.contacts.contains_key(id) {
            return Err("Нет в друзьях".into());
        }
        if v.active.is_some() {
            return Err("Уже идёт передача".into());
        }
        if !valid(&file) {
            return Err("Недопустимое имя файла".into());
        }
        self.mode
            .send_replace(if incoming { Mode::Ask } else { Mode::Run });
        v.active = Some(Job {
            token: rand::random::<u32>() as u64,
            peer: id.into(),
            file,
            size,
            incoming,
            status: if incoming { "ask" } else { "connect" }.into(),
            ..Default::default()
        });
        Ok(())
    }
    pub fn action(&self, token: u64, cmd: String) {
        let mut v = self.view.lock().unwrap();
        if let Some(j) = v.active.as_mut().filter(|j| j.token == token) {
            let mode = match (cmd.as_str(), j.status.as_str()) {
                ("accept", "ask") => {
                    j.status = "transfer".into();
                    Mode::Run
                }
                ("pause", "transfer") if !j.incoming => {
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
            self.mode.send_replace(mode);
        }
    }
    pub async fn control(
        &self,
        f: impl std::future::Future<Output = ResultOf<String>>,
    ) -> ResultOf<String> {
        let mut rx = self.mode.subscribe();
        tokio::select! {biased;_ = rx.wait_for(|x|*x==Mode::Cancel)=>Err("Отменено".into()),result=f=>result}
    }
    pub fn end(&self, result: ResultOf<String>) {
        let mut v = self.view.lock().unwrap();
        let mut j = v.active.take().unwrap();
        j.finished = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        j.samples.clear();
        j.status = if result.is_ok() { "done" } else { "error" }.into();
        j.message = result.unwrap_or_else(|e| e.to_string());
        v.history.insert(0, j);
        v.history.truncate(50);
        let _ = fs::write(
            self.dir.join("history.json"),
            serde_json::to_vec(&v.history).unwrap(),
        );
    }
    pub fn update(&self, f: impl FnOnce(&mut Job)) {
        f(self.view.lock().unwrap().active.as_mut().unwrap())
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
        timeout(Duration::from_secs(if full { 35 } else { 15 }), async {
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
                tx.write_all(&[known.len() as u8]).await?;
                tx.write_all(known.as_bytes()).await?;
                let bytes = rx.read_to_end(65537).await?;
                if bytes.first() == Some(&1) {
                    self.picture(&id, &bytes[1..])?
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
    pub async fn send(&self, ep: Endpoint, addr: EndpointAddr, path: PathBuf) -> ResultOf<String> {
        let mut file = tokio::fs::File::open(path).await?;
        let conn = self.connect(&ep, addr).await?;
        let (mut tx, mut rx) = conn.open_bi().await?;
        let (name, size) = {
            let v = self.view.lock().unwrap();
            let j = v.active.as_ref().unwrap();
            (j.file.clone(), j.size)
        };
        tx.write_all(&(name.len() as u16).to_be_bytes()).await?;
        tx.write_all(name.as_bytes()).await?;
        tx.write_all(&size.to_be_bytes()).await?;
        self.update(|j| j.status = "wait".into());
        let mut reply = [0];
        timeout(WAIT, rx.read_exact(&mut reply))
            .await
            .map_err(|_| "Нет ответа от получателя")??;
        if reply[0] != 1 {
            return Err("Отклонено".into());
        }
        self.update(|j| j.status = "transfer".into());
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
        self.update(|j| {
            j.resumed = meter.done;
            j.done = meter.done
        });
        let mut mode = self.mode.subscribe();
        while meter.done < size {
            timeout(WAIT, mode.wait_for(|m| *m != Mode::Pause)).await??;
            let chunk = meter.chunk();
            file.read_exact(chunk).await?;
            let cap = self.limit.load(std::sync::atomic::Ordering::Relaxed);
            if cap == 0 {
                timeout(WAIT, tx.write_all(chunk)).await??;
            } else {
                for part in chunk.chunks(32768) {
                    let t = Instant::now();
                    timeout(WAIT, tx.write_all(part)).await??;
                    tokio::time::sleep_until(
                        t + Duration::from_secs_f64(part.len() as f64 / cap as f64),
                    )
                    .await;
                }
            }
            meter.tick(self, &conn);
        }
        tx.write_all(&meter.hash.finalize()).await?;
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
            if kind == 2 || kind == 3 {
                return timeout(Duration::from_secs(12), async {
                    if kind == 2 {
                        tx.write_all(&[2]).await?;
                        let mut known = vec![0; rx.read_u8().await? as usize];
                        rx.read_exact(&mut known).await?;
                        let photo = self.photo("0")?;
                        let hash = if photo.is_empty() {
                            String::new()
                        } else {
                            digest(&photo)
                        };
                        if hash.as_bytes() == known {
                            tx.write_all(&[0]).await?
                        } else {
                            tx.write_all(&[1]).await?;
                            tx.write_all(&photo).await?
                        }
                    } else {
                        let text = String::from_utf8(rx.read_to_end(8192).await?)?;
                        self.record(&id, text, false)?;
                        tx.write_all(&[3]).await?;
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
        self.begin(&id, name.clone(), size, true)?;
        let receive = async {
            let mut mode = self.mode.subscribe();
            tokio::select! {r=timeout(Duration::from_secs(110),mode.wait_for(|x|*x==Mode::Run))=>{r??;},_=conn.closed()=>return Err("Соединение закрыто".into())}
            if folder == self.folder {
                fs::create_dir_all(&folder)?
            } else if !folder.is_dir() {
                return Err("Папка загрузок недоступна".into());
            }
            let dest = folder.join(&name);
            if dest.exists() {
                return Err("Такой файл уже существует".into());
            }
            let key = Sha256::digest(format!("{id}:{size}:{name}").as_bytes());
            let parts = folder.join(".yeet-parts");
            fs::create_dir_all(&parts)?;
            let partial = parts.join(format!("{key:x}.part"));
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
            self.update(|j| {
                j.resumed = meter.done;
                j.done = meter.done
            });
            while meter.done < size {
                let chunk = meter.chunk();
                timeout(WAIT, rx.read_exact(chunk)).await??;
                out.write_all(chunk).await?;
                meter.tick(self, &conn);
            }
            let mut digest = [0; 32];
            timeout(WAIT, rx.read_exact(&mut digest)).await??;
            if digest[..] != meter.hash.finalize()[..] {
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
            let _ = fs::remove_file(partial);
            Ok("Получено · SHA-256 совпадает".into())
        };
        let result = self.control(receive).await;
        let ok = result.is_ok();
        self.end(result);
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
    fn tick(&mut self, app: &App, conn: &Connection) {
        let n = (self.size - self.done).min(self.buf.len() as u64) as usize;
        self.hash.update(&self.buf[..n]);
        self.done += n as u64;
        let secs = self.last.elapsed().as_secs_f64();
        if secs < 0.35 && self.done != self.size {
            return;
        }
        app.update(|j| {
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
                a.deliver(&ea, addr.clone(), &id, "Привет!".into()).await?;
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
            a.begin(&id, "example.bin".into(), data.len() as u64, false)?;
            let client = a.clone();
            let future = client.control(client.send(ea.clone(), addr.clone(), file.clone()));
            let decision = async {
                if phase == 0 {
                    return;
                }
                loop {
                    let token = b.view.lock().unwrap().active.as_ref().map(|j| j.token);
                    if let Some(t) = token {
                        b.action(t, if phase == 1 { "cancel" } else { "accept" }.into());
                        if phase == 2 {
                            loop {
                                let j = a.view.lock().unwrap().active.clone().unwrap();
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
            a.end(result);
            let dest = custom.join("example.bin");
            if phase == 2 {
                assert!(start.elapsed().as_secs_f64() >= 0.45);
                timeout(Duration::from_secs(5), async {
                    while b.view.lock().unwrap().active.is_some() {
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
        Ok(())
    }
    pub fn messages(&self, id: &str) -> ResultOf<Vec<Message>> {
        self.friend(id)?;
        history(&self.dir, id)
    }
    fn record(&self, id: &str, text: String, mine: bool) -> ResultOf {
        if text.trim().is_empty() || text.len() > 8192 {
            return Err("Длина сообщения".into());
        }
        let _guard = self.social.lock().unwrap();
        let mut rows = self.messages(id)?;
        let key = rand::random::<u32>() as u64;
        rows.push(Message {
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
        v.online.insert(id.into(), true);
        Ok(())
    }
    pub async fn chat(&self, id: String, text: String) -> ResultOf {
        self.friend(&id)?;
        let addr = id.parse::<iroh::EndpointId>()?.into();
        self.deliver(self.endpoint.get().ok_or("Сеть")?, addr, &id, text)
            .await
    }
    async fn deliver(&self, ep: &Endpoint, addr: EndpointAddr, id: &str, text: String) -> ResultOf {
        if text.trim().is_empty() || text.len() > 8192 {
            return Err("Длина сообщения".into());
        }
        timeout(Duration::from_secs(15), async {
            let c = self.connect(ep, addr).await?;
            let (mut tx, mut rx) = c.open_bi().await?;
            tx.write_all(&[0, 0, 3]).await?;
            tx.write_all(text.as_bytes()).await?;
            tx.finish()?;
            if rx.read_u8().await? != 3 {
                return Err("Обновите Yeet".into());
            }
            self.record(id, text, true)
        })
        .await?
    }
}

fn relay_hint(region: &str) -> Option<iroh::RelayUrl> {
    match region {
        "euc1-1" | "use1-1" | "usw1-1" | "aps1-1" => {
            format!("https://{region}.relay.n0.iroh.link./")
                .parse()
                .ok()
        }
        _ => None,
    }
}

fn lan_hint(s: &str) -> Option<std::net::SocketAddrV4> {
    let ip = s
        .strip_prefix("lan-")?
        .parse::<std::net::SocketAddrV4>()
        .ok()?;
    (ip.ip().is_private() && ip.port() > 0).then_some(ip)
}
#[test]
fn local_codes() {
    assert!(lan_hint("lan-192.168.1.3:51001").is_some());
    for s in [
        "lan-127.0.0.1:1000",
        "lan-1.1.1.1:1111",
        "lan-10.0.0.1:0",
        "lan-example.org:1234",
    ] {
        assert!(lan_hint(s).is_none())
    }
}
