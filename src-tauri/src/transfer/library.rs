//! Signed manifests and in-place shares. The database never holds file contents.
use super::*;
use bao_tree::{
    BaoTree, ChunkNum, ChunkRanges,
    io::{
        outboard::PreOrderOutboard,
        sync::{CreateOutboard, encode_ranges_validated},
    },
};
use iroh_blobs::{
    Hash,
    get::fsm,
    protocol::{GetRequest, Request},
    store::IROH_BLOCK_SIZE,
};
use rusqlite::{Connection as Db, params};
use std::{collections::BTreeSet, path::Path};
use tokio::sync::Semaphore;

mod cloud;
mod games;
mod preview;
mod queue;
pub(crate) use queue::Item;
pub(super) const CATALOG: &[u8] = b"yeet/catalog/1";
pub(super) const DATA: &[u8] = b"yeet/verified/1";
const PIECE: u64 = 1024 * 1024;
const MAX_CATALOG: usize = 4 * 1024 * 1024;
const MAX_FILES: usize = 8192;

type Seed = (Offer, PathBuf, bool);
type Remote = (String, Offer, i64);
pub(super) struct Library {
    // Read and invalidate under the DB lock. Progress writes do not change
    // manifests, so range requests and UI events can share immutable snapshots.
    local_cache: Mutex<Option<Arc<[Seed]>>>,
    remote_cache: Mutex<Option<Arc<[Remote]>>>,
    access: Mutex<cloud::Access>,
    db: Mutex<Db>,
    index: PathBuf,
    #[cfg(test)]
    served: std::sync::atomic::AtomicUsize,
    preview: Mutex<Option<Arc<preview::Session>>>,
    serving: Semaphore,
    sessions: std::sync::atomic::AtomicUsize,
    uploaded: Mutex<(Instant, u64, u64)>,
    scanning: Semaphore,
    running: Mutex<BTreeSet<String>>,
    pub(super) wake: tokio::sync::Notify,
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Entry {
    path: String,
    size: u64,
    hash: Option<Hash>,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Manifest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    nonce: Option<String>,
    author: String,
    audience: Vec<String>,
    name: String,
    files: Vec<Entry>,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Offer {
    manifest: Manifest,
    signature: Vec<u8>,
}

impl Manifest {
    fn message(&self) -> ResultOf<Vec<u8>> {
        let mut bytes = b"yeet/catalog/1\0".to_vec();
        serde_json::to_writer(&mut bytes, self)?;
        Ok(bytes)
    }
    fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
    fn allows(&self, id: &str) -> bool {
        self.author == id || self.audience.iter().any(|a| a == id)
    }
    fn folder(&self) -> bool {
        self.files[0].hash.is_none()
    }
    fn validate(&self) -> ResultOf {
        if self.files.is_empty()
            || self.files.len() > MAX_FILES
            || !valid(&self.name)
            || self.name.eq_ignore_ascii_case(".yeet-parts")
            || self.audience.is_empty()
            || self.audience.len() > 128
            || self
                .audience
                .iter()
                .any(|s| s.parse::<iroh::EndpointId>().is_err())
        {
            return Err("Некорректная публикация".into());
        }
        let mut seen = BTreeMap::new();
        let mut total = 0u64;
        for (i, f) in self.files.iter().enumerate() {
            let lower = f.path.to_lowercase();
            if (i == 0 && !f.path.is_empty())
                || (i > 0
                    && (f.path.len() > 2048
                        || !f.path.split('/').all(valid)
                        || seen.get(lower.rsplit_once('/').map_or("", |x| x.0)) != Some(&true)))
                || seen.insert(lower, f.hash.is_none()).is_some()
                || (f.hash.is_none() && f.size != 0)
            {
                return Err("Небезопасный путь в публикации".into());
            }
            total = total
                .checked_add(f.size)
                .filter(|n| *n <= 1 << 44)
                .ok_or("Слишком большой объём")?;
        }
        Ok(())
    }
}
impl Offer {
    fn id(&self) -> String {
        blake3::hash(&self.signature).to_hex().to_string()
    }
    fn verify(&self, local: &str, peer: &str) -> ResultOf {
        let m = &self.manifest;
        if m.nonce.is_none() && (!m.allows(local) || !m.allows(peer)) {
            return Err("Нет доступа".into());
        }
        m.validate()?;
        let key = m.author.parse::<iroh::EndpointId>()?;
        let sig = iroh::Signature::from_bytes(self.signature.as_slice().try_into()?);
        key.verify(&m.message()?, &sig)?;
        Ok(())
    }
}

pub(super) fn plain(path: &Path) -> ResultOf<fs::Metadata> {
    let meta = path.symlink_metadata()?;
    #[cfg(windows)]
    if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
        return Err("Ссылки не поддерживаются".into());
    }
    if meta.is_symlink() || !(meta.is_dir() || meta.is_file()) {
        return Err("Ожидался файл или папка".into());
    }
    Ok(meta)
}
fn safe_child(root: &Path, rel: &str) -> ResultOf<PathBuf> {
    let mut path = root.to_owned();
    plain(&path)?;
    if !rel.is_empty() {
        for name in rel.split('/') {
            if !valid(name) {
                return Err("Недопустимый путь".into());
            }
            path.push(name);
            plain(&path)?;
        }
    }
    Ok(path)
}

impl Library {
    pub(super) fn open(dir: &Path) -> ResultOf<Self> {
        let index = dir.join("proofs");
        fs::create_dir_all(&index)?;
        let db = Db::open(dir.join("library.sqlite3"))?;
        db.execute_batch("
            PRAGMA journal_mode=WAL;
            PRAGMA foreign_keys=ON; BEGIN IMMEDIATE;
            CREATE TABLE IF NOT EXISTS upgrades(version INTEGER PRIMARY KEY);
 CREATE TABLE IF NOT EXISTS game_installs(job TEXT PRIMARY KEY REFERENCES jobs(id) ON DELETE CASCADE,trusted INTEGER NOT NULL DEFAULT 0);
 CREATE TABLE IF NOT EXISTS wishes(id TEXT PRIMARY KEY,folder TEXT,paused INT DEFAULT 0);
 CREATE TABLE IF NOT EXISTS totals(day TEXT PRIMARY KEY,sent INTEGER,received INTEGER,dirty INT);
 CREATE TABLE IF NOT EXISTS counted(key TEXT PRIMARY KEY);
 CREATE TABLE IF NOT EXISTS offers(id TEXT,peer TEXT,body TEXT NOT NULL,seen INTEGER DEFAULT(unixepoch()),PRIMARY KEY(id,peer));
            CREATE TABLE IF NOT EXISTS seeds(id TEXT PRIMARY KEY,body TEXT NOT NULL,root TEXT NOT NULL,enabled INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS jobs(id TEXT PRIMARY KEY,body TEXT NOT NULL,folder TEXT NOT NULL,status TEXT NOT NULL,done INTEGER DEFAULT 0,error TEXT DEFAULT '',seed INTEGER NOT NULL,retry INTEGER DEFAULT 0);
            CREATE TABLE IF NOT EXISTS selections(job TEXT PRIMARY KEY REFERENCES jobs(id) ON DELETE CASCADE,entries TEXT NOT NULL,bytes INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS finalizing(job TEXT PRIMARY KEY REFERENCES jobs(id) ON DELETE CASCADE);
            CREATE TABLE IF NOT EXISTS pieces(job TEXT REFERENCES jobs(id) ON DELETE CASCADE,entry INTEGER,part INTEGER,digest BLOB NOT NULL,PRIMARY KEY(job,entry,part));
             UPDATE seeds SET enabled=0 WHERE id IN (SELECT id FROM jobs) AND NOT EXISTS(SELECT 1 FROM upgrades WHERE version=93);
 UPDATE jobs SET seed=0 WHERE NOT EXISTS(SELECT 1 FROM upgrades WHERE version=93);
 INSERT OR IGNORE INTO upgrades VALUES(93);
UPDATE jobs SET status='queued' WHERE status IN ('loading','waiting'); COMMIT;
        ")?;
        Ok(Self {
            #[cfg(test)]
            served: Default::default(),
            local_cache: Default::default(),
            remote_cache: Default::default(),
            access: Default::default(),
            db: Mutex::new(db),
            index,
            preview: Default::default(),
            serving: Semaphore::new(12),
            sessions: Default::default(),
            uploaded: Mutex::new((Instant::now(), 0, 0)),
            scanning: Semaphore::new(1),
            running: Default::default(),
            wake: Default::default(),
        })
    }
    // Bao outboards contain only tree nodes (about 0.39% of the input).
    fn index_file(&self, path: &Path, size: u64, expected: Option<Hash>) -> ResultOf<Hash> {
        let file = fs::File::open(path)?;
        if file.metadata()?.len() != size {
            return Err("Размер файла изменился".into());
        }
        let mut temp = tempfile::NamedTempFile::new_in(&self.index)?;
        let mut tree = PreOrderOutboard {
            tree: BaoTree::new(size, IROH_BLOCK_SIZE),
            root: blake3::Hash::from([0; 32]),
            data: temp.as_file_mut(),
        };
        tree.init_from(std::io::BufReader::new(file))?;
        let hash = Hash::from(tree.root);
        if expected.is_some_and(|h| h != hash) {
            return Err("Не совпадает BLAKE3".into());
        }
        temp.persist(self.index.join(hash.to_string()))?;
        Ok(hash)
    }
    fn scan(&self, root: &Path) -> ResultOf<Vec<Entry>> {
        let mut todo = vec![String::new()];
        let mut files = vec![];
        while let Some(rel) = todo.pop() {
            let path = safe_child(root, &rel)?;
            let meta = plain(&path)?;
            let (size, hash) = if meta.is_file() {
                (meta.len(), Some(self.index_file(&path, meta.len(), None)?))
            } else {
                let mut children = vec![];
                for item in fs::read_dir(&path)? {
                    let n = item?
                        .file_name()
                        .into_string()
                        .map_err(|_| "Имя не в UTF-8")?;
                    if n.eq_ignore_ascii_case(".yeet-parts") {
                        continue;
                    }
                    if !valid(&n) || files.len() + todo.len() + children.len() + 2 > MAX_FILES {
                        return Err("Недопустимое имя или слишком много файлов".into());
                    }
                    children.push(if rel.is_empty() {
                        n
                    } else {
                        format!("{rel}/{n}")
                    });
                }
                children.sort();
                todo.extend(children.into_iter().rev());
                (0, None)
            };
            files.push(Entry {
                path: rel,
                size,
                hash,
            });
        }
        Ok(files)
    }
    pub(super) fn forget(&self, id: &str) -> ResultOf {
        let db = self.db.lock().unwrap();
        db.execute("DELETE FROM offers WHERE peer=?", [id])?;
        self.remote_cache.lock().unwrap().take();
        Ok(())
    }
    fn seeds(&self) -> ResultOf<Arc<[Seed]>> {
        let db = self.db.lock().unwrap();
        let mut cache = self.local_cache.lock().unwrap();
        if let Some(rows) = cache.as_ref() {
            return Ok(rows.clone());
        }
        let mut stmt = db.prepare("SELECT body,root,enabled FROM seeds ORDER BY id")?;
        let rows: Arc<[Seed]> = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, bool>(2)?,
                ))
            })?
            .map(|row| {
                let (s, p, on) = row?;
                Ok((serde_json::from_str(&s)?, PathBuf::from(p), on))
            })
            .collect::<ResultOf<_>>()?;
        *cache = Some(rows.clone());
        Ok(rows)
    }
    fn catalog(&self, id: &str, known: Option<[u8; 32]>) -> ResultOf<Vec<u8>> {
        let mut list = vec![];
        let seeds = self.seeds()?;
        for (offer, root, on) in seeds.iter() {
            if *on && self.allowed(offer, id, true) && plain(root).is_ok() {
                list.push(offer)
            }
        }
        let fingerprint = list.iter().map(|o| o.id()).collect::<String>();
        if known.as_ref() == Some(blake3::hash(fingerprint.as_bytes()).as_bytes()) {
            return Ok(vec![0]);
        }
        let data = serde_json::to_vec(&list)?;
        if list.len() > 512 || data.len() > MAX_CATALOG {
            return Err("Каталог слишком большой".into());
        }
        Ok(data)
    }
    fn store_offers(&self, peer: &str, local: &str, data: &[u8]) -> ResultOf<bool> {
        let mut offers: Vec<Offer> = serde_json::from_slice(data)?;
        offers.retain(|o| self.allowed(o, peer, false));
        if offers.len() > 512 {
            return Err("Слишком много публикаций".into());
        }
        let mut ids = BTreeSet::new();
        for offer in &offers {
            offer.verify(local, peer)?;
            ids.insert(offer.id());
        }
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        let old = tx
            .prepare("SELECT id FROM offers WHERE peer=?")?
            .query_map([peer], |r| r.get::<_, String>(0))?
            .collect::<Result<BTreeSet<_>, _>>()?;
        if old == ids {
            return Ok(false);
        }
        for id in old.difference(&ids) {
            tx.execute(
                "DELETE FROM offers WHERE peer=? AND id=?",
                params![peer, id],
            )?;
        }
        for offer in &offers {
            tx.execute(
                "INSERT OR IGNORE INTO offers(id,peer,body) VALUES(?,?,?)",
                params![offer.id(), peer, serde_json::to_string(&offer)?],
            )?;
        }
        tx.commit()?;
        self.remote_cache.lock().unwrap().take();
        drop(db);
        for o in offers {
            self.promote(&o.id())?;
        }
        Ok(true)
    }
}

impl App {
    pub fn upload_rate(&self) -> u64 {
        let r = self.library.uploaded.lock().unwrap();
        if r.0.elapsed() > Duration::from_secs(2) {
            0
        } else {
            r.2
        }
    }
    pub fn busy(&self) -> bool {
        !self.view.lock().unwrap().active.is_empty()
            || self
                .library
                .sessions
                .load(std::sync::atomic::Ordering::SeqCst)
                > 0
            || self.library.preview.lock().unwrap().is_some()
            || !self.library.running.lock().unwrap().is_empty()
            || self.library.scanning.available_permits() == 0
    }

    pub fn publish(&self, path: PathBuf, audience: Vec<String>) -> ResultOf {
        self.create_offer(path, audience, false).map(|_| ())
    }
    fn create_offer(&self, path: PathBuf, audience: Vec<String>, managed: bool) -> ResultOf<Offer> {
        self.make_offer(path, audience, managed, None)
    }
    fn make_offer(
        &self,
        path: PathBuf,
        mut audience: Vec<String>,
        managed: bool,
        game: Option<games::Game>,
    ) -> ResultOf<Offer> {
        let _permit = self
            .library
            .scanning
            .try_acquire()
            .map_err(|_| "Уже идёт индексация")?;
        if self.installing.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("Установка обновления".into());
        }
        let ep = self.endpoint.get().ok_or("Сеть ещё не готова")?;
        let private = self.dir.canonicalize()?;
        plain(&path)?;
        let root = path.canonicalize()?;
        if root.starts_with(&private)
            || private.starts_with(&root)
            || root
                .components()
                .any(|c| c.as_os_str().eq_ignore_ascii_case(".yeet-parts"))
        {
            return Err("Нельзя публиковать профиль или временные файлы".into());
        }
        {
            let view = self.view.lock().unwrap();
            let extra = audience
                .iter()
                .filter_map(|id| view.account.group(id))
                .flat_map(|p| p.devices.iter().cloned())
                .collect::<Vec<_>>();
            audience.extend(extra);
        }
        audience.sort();
        audience.dedup();
        for id in &audience {
            self.friend(id)?
        }
        if managed {
            audience = vec![ep.id().to_string()]
        }
        if audience.is_empty() {
            return Err("Выберите друзей".into());
        }
        let mut manifest = Manifest {
            nonce: managed.then(|| format!("{:032x}", rand::random::<u128>())),
            author: ep.id().to_string(),
            audience,
            name: root
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("Выберите файл или подпапку")?
                .to_owned(),
            files: self.library.scan(&root)?,
        };
        manifest.validate()?;
        if let Some(game) = game {
            game.validate(&manifest)?;
            // Keep the signed, opaque nonce readable by 0.9.4 clients.
            manifest.nonce = Some(format!(
                "game1:{:032x}:{}",
                rand::random::<u128>(),
                serde_json::to_string(&game)?
            ));
        }
        let signature = ep
            .secret_key()
            .sign(&manifest.message()?)
            .to_bytes()
            .to_vec();
        let offer = Offer {
            manifest,
            signature,
        };
        let body = serde_json::to_string(&offer)?;
        let db = self.library.db.lock().unwrap();
        let (count, len): (usize, usize) = db.query_row(
            "SELECT count(*),coalesce(sum(length(cast(body AS BLOB))+1),0)
             FROM seeds WHERE enabled AND id<>?",
            [offer.id()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if count >= 512 || len + body.len() + 2 > MAX_CATALOG {
            return Err("Каталог заполнен".into());
        }
        db.execute(
            "INSERT OR REPLACE INTO seeds VALUES(?,?,?,1)",
            params![offer.id(), body, root.to_str().ok_or("Неверный путь")?],
        )?;
        self.library.local_cache.lock().unwrap().take();
        self.changed.notify_one();
        Ok(offer)
    }
    pub(super) async fn refresh_catalog(&self, id: &str) -> ResultOf {
        self.friend(id)?;
        let ep = self.endpoint.get().ok_or("Нет сети")?;
        let conn = self
            .dial(ep, id.parse::<iroh::EndpointId>()?.into(), CATALOG)
            .await?;
        let (mut tx, mut rx) = conn.open_bi().await?;
        let known = {
            let db = self.library.db.lock().unwrap();
            let mut query = db.prepare("SELECT id FROM offers WHERE peer=? ORDER BY id")?;
            query
                .query_map([id], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?
                .concat()
        };
        tx.write_all(blake3::hash(known.as_bytes()).as_bytes())
            .await?;
        tx.finish()?;
        let data = rx.read_to_end(MAX_CATALOG).await?;
        if data == [0] {
            return Ok(());
        }
        self.friend(id)?;
        if self.library.store_offers(id, &ep.id().to_string(), &data)? {
            self.changed.notify_one();
            self.library.wake.notify_one();
        }
        Ok(())
    }
    pub(super) async fn serve(&self, conn: Connection, id: String) -> ResultOf {
        let catalog = conn.alpn() == CATALOG;
        struct Sending<'a>(&'a App);
        impl Drop for Sending<'_> {
            fn drop(&mut self) {
                self.0
                    .library
                    .sessions
                    .fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                self.0.changed.notify_one();
            }
        }
        let _sending = if !catalog {
            self.library
                .sessions
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.changed.notify_one();
            Some(Sending(self))
        } else {
            None
        };
        loop {
            let (mut tx, mut rx) = timeout(Duration::from_secs(30), conn.accept_bi()).await??;
            let _slot = self.library.serving.try_acquire()?;
            if self.installing.load(std::sync::atomic::Ordering::SeqCst) {
                return Ok(());
            }
            self.friend(&id)?;
            if catalog {
                let mut known = [0; 32];
                timeout(Duration::from_secs(5), rx.read_exact(&mut known)).await??;
                let bytes = self.library.catalog(&id, Some(known))?;
                timeout(Duration::from_secs(20), tx.write_all(&bytes)).await??;
                tx.finish()?;
                let _ = timeout(Duration::from_secs(5), tx.stopped()).await;
                return Ok(());
            }
            let (Request::Get(req), _) =
                timeout(Duration::from_secs(6), Request::read_async(&mut rx)).await??
            else {
                return Err("Ожидался Get".into());
            };
            let (data, payload) = self.response(&id, req).await?;
            timeout(Duration::from_secs(90), async {
                for part in data.chunks(65536) {
                    self.friend(&id)?;
                    self.throttle(part.len()).await;
                    tx.write_all(part).await?;
                    let mut meter = self.library.uploaded.lock().unwrap();
                    meter.1 += part.len() as u64;
                    let secs = meter.0.elapsed().as_secs_f64();
                    if secs > 0.5 {
                        meter.2 = (meter.1 as f64 / secs) as u64;
                        meter.0 = Instant::now();
                        meter.1 = 0;
                    }
                }
                tx.finish()?;
                if self.view.lock().unwrap().drive["participate"] == true {
                    self.library.db.lock().unwrap().execute(
                        "insert into totals values(date('now'),?,0,1) on conflict(day) do update set sent=sent+excluded.sent,dirty=1",
                        [payload],
                    )?;
                }
                #[cfg(test)]
                self.library
                    .served
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
            })
            .await??;
        }
    }
    async fn response(&self, id: &str, req: GetRequest) -> ResultOf<(Vec<u8>, u64)> {
        self.friend(id)?;
        let Some((0, ranges)) = req.ranges.as_single() else {
            return Err("Ожидался один диапазон".into());
        };
        let [ChunkNum(start), ChunkNum(end)] = ranges.boundaries() else {
            return Err("Недопустимый диапазон".into());
        };
        if start >= end || end - start > PIECE / 1024 {
            return Err("Недопустимый размер запроса".into());
        }
        for (offer, root, on) in self.library.seeds()?.iter() {
            if !*on || !self.library.allowed(offer, id, true) {
                continue;
            }
            let Some(entry) = offer
                .manifest
                .files
                .iter()
                .find(|f| f.hash == Some(req.hash))
            else {
                continue;
            };
            let size = entry.size;
            if *end > size.div_ceil(1024) {
                return Err("Запрос за границей файла".into());
            }
            let Ok(path) = safe_child(root, &entry.path) else {
                continue;
            };
            if !path.canonicalize()?.starts_with(root) || plain(&path)?.len() != size {
                continue;
            }
            let index = self.library.index.join(req.hash.to_string());
            let payload = (end * 1024).min(size) - start * 1024;
            let ranges = ranges.clone();
            return tokio::task::spawn_blocking(move || {
                let proof = PreOrderOutboard {
                    tree: BaoTree::new(size, IROH_BLOCK_SIZE),
                    root: req.hash.into(),
                    data: fs::File::open(index)?,
                };
                let mut bytes = size.to_le_bytes().to_vec();
                encode_ranges_validated(fs::File::open(path)?, proof, &ranges, &mut bytes)?;
                Ok((bytes, payload))
            })
            .await?;
        }
        Err("Нет доступа или источник отключён".into())
    }
}

fn request(hash: Hash, size: u64, index: u64) -> GetRequest {
    let start = index * PIECE;
    let ranges = ChunkRanges::from(
        ChunkNum(start / 1024)..ChunkNum((start + PIECE).min(size).div_ceil(1024)),
    );
    GetRequest::blob_ranges(hash, ranges)
}
async fn fetch(conn: Connection, hash: Hash, size: u64, index: u64) -> ResultOf<Vec<u8>> {
    fetch_range(
        conn,
        request(hash, size, index),
        size,
        (size - index * PIECE).min(PIECE),
    )
    .await
}
async fn fetch_range(
    conn: Connection,
    request: GetRequest,
    size: u64,
    len: u64,
) -> ResultOf<Vec<u8>> {
    let get = fsm::start(conn, request, Default::default()).next().await?;
    let fsm::ConnectedNext::StartRoot(root) = get.next().await? else {
        return Err("Нет данных".into());
    };
    let (content, reported) = root.next().next().await?;
    if reported != size {
        return Err("Неверный размер".into());
    }
    let (_, bytes) = content.concatenate_into_vec().await?;
    if bytes.len() as u64 != len {
        return Err("Неполный ответ".into());
    }
    Ok(bytes)
}
