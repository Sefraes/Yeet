//! Persistent local references only. No payloads or paths are sent to Auth.
use super::*;
use rusqlite::{Connection as Db, OptionalExtension, params};
use std::collections::BTreeSet;
use std::path::Path;

pub(super) struct Outbox {
    db: Mutex<Db>,
    pub(super) wake: tokio::sync::Notify,
    pub(super) modern: Mutex<BTreeSet<String>>,
}
#[derive(Clone, Serialize)]
pub struct Pending {
    key: String,
    id: String,
    path: String,
    error: String,
}
struct Task {
    row: Pending,
    hash: Vec<u8>,
    pinned: Option<String>,
}
struct Prepared {
    path: PathBuf,
    name: String,
    size: u64,
    hash: Vec<u8>,
    _archive: Option<tempfile::NamedTempFile>,
}
fn prepare(app: &App, path: &Path) -> ResultOf<Prepared> {
    let real = path
        .canonicalize()
        .map_err(|_| "Файл перемещён или удалён.")?;
    let private = app.dir.canonicalize()?;
    if real.starts_with(&private)
        || private.starts_with(&real)
        || real
            .components()
            .any(|c| c.as_os_str().eq_ignore_ascii_case(".yeet-parts"))
    {
        return Err("Папку профиля и незавершённые загрузки отправить нельзя.".into());
    }
    let mut name = path
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or("Выберите файл или подпапку.")?
        .to_owned();
    let archive = if real.is_dir() {
        name.push_str(".zip");
        Some(crate::pack(real.clone())?)
    } else {
        None
    };
    if !valid(&name) {
        return Err("Переименуйте файл.".into());
    }
    let source = archive
        .as_ref()
        .map(|t| t.path().to_owned())
        .unwrap_or(real);
    let mut file = fs::File::open(&source)?;
    if !file.metadata()?.is_file() {
        return Err("Выберите обычный файл.".into());
    }
    let mut sha = Sha256::new();
    let size = std::io::copy(&mut file, &mut sha)?;
    Ok(Prepared {
        path: source,
        name,
        size,
        hash: sha.finalize().to_vec(),
        _archive: archive,
    })
}
impl Outbox {
    pub(super) fn open(dir: &Path) -> ResultOf<Self> {
        let db = Db::open(dir.join("personal.sqlite3"))?;
        db.execute_batch("PRAGMA journal_mode=WAL;
            CREATE TABLE IF NOT EXISTS pending(key TEXT PRIMARY KEY, peer TEXT NOT NULL, path TEXT NOT NULL,
            hash BLOB NOT NULL,pinned TEXT,attempt INTEGER DEFAULT 0,retry INTEGER DEFAULT 0,error TEXT DEFAULT '',
            busy INTEGER DEFAULT 0,priority INTEGER DEFAULT 0, UNIQUE(peer,path));
            CREATE TABLE IF NOT EXISTS consent(peer TEXT,tag TEXT,folder TEXT,stamp INTEGER,state TEXT,PRIMARY KEY(peer,tag));
            UPDATE pending SET busy=0,retry=0;
            DELETE FROM consent WHERE stamp<unixepoch()-604800;")?;
        Ok(Self {
            db: Mutex::new(db),
            wake: Default::default(),
            modern: Default::default(),
        })
    }
    pub(super) fn revoke(&self, peer: &str) {
        let db = self.db.lock().unwrap();
        let _ = db.execute(
            "DELETE FROM pending WHERE peer=? OR pinned=?",
            params![peer, peer],
        );
        let _ = db.execute("DELETE FROM consent WHERE peer=?", [peer]);
    }
    pub(super) fn receipt(&self, peer: &str, tag: &str, folder: &str) -> ResultOf<Option<String>> {
        Ok(self.db.lock().unwrap().query_row("SELECT state FROM consent WHERE peer=? AND tag=? AND folder=? AND stamp>unixepoch()-604800",
            params![peer,tag,folder],|r|r.get(0)).optional()?)
    }
    pub(super) fn remember(&self, peer: &str, tag: &str, folder: &str, state: &str) -> ResultOf {
        self.db.lock().unwrap().execute(
            "INSERT OR REPLACE INTO consent VALUES(?,?,?,unixepoch(),?)",
            params![peer, tag, folder, state],
        )?;
        Ok(())
    }
    fn ready(&self, visible: bool) -> ResultOf<Vec<Task>> {
        let db = self.db.lock().unwrap();
        let mut stmt=db.prepare("SELECT key,peer,path,error,hash,pinned FROM pending WHERE busy=0 AND (? OR (error='' AND retry<=unixepoch())) ORDER BY priority DESC,rowid")?;
        Ok(stmt
            .query_map([visible], |r| {
                Ok(Task {
                    row: Pending {
                        key: r.get(0)?,
                        id: r.get(1)?,
                        path: r.get(2)?,
                        error: r.get(3)?,
                    },
                    hash: r.get(4)?,
                    pinned: r.get(5)?,
                })
            })?
            .collect::<Result<_, _>>()?)
    }
}
impl App {
    pub fn pending(&self) -> Vec<Pending> {
        self.outbox
            .ready(true)
            .unwrap_or_default()
            .into_iter()
            .map(|t| t.row)
            .collect()
    }
    pub fn queue_action(&self, key: &str, action: &str) -> ResultOf {
        let sql = match action {
            "cancel" => "DELETE FROM pending WHERE key=? AND busy=0",
            "retry" => "UPDATE pending SET error='',retry=0 WHERE key=? AND busy=0",
            "first" => {
                "UPDATE pending SET priority=1+(SELECT coalesce(max(priority),0) FROM pending) WHERE key=? AND busy=0"
            }
            _ => return Err("Неизвестная команда".into()),
        };
        self.outbox.db.lock().unwrap().execute(sql, [key])?;
        self.changed.notify_one();
        self.outbox.wake.notify_one();
        if action == "retry" {
            self.wake.notify_one();
        }
        Ok(())
    }
    pub fn enqueue(&self, id: &str, path: PathBuf) -> ResultOf {
        self.friend(id)?;
        let file = prepare(self, &path)?;
        let key = format!("{:032x}", rand::random::<u128>());
        let view = self.view.lock().unwrap();
        if !view.contacts.contains_key(id) {
            return Err("Друг удалён".into());
        }
        let n = self.outbox.db.lock().unwrap().execute(
            "INSERT OR IGNORE INTO pending(key,peer,path,hash) VALUES(?,?,?,?)",
            params![
                key,
                id,
                path.to_str().ok_or("Недопустимый путь")?,
                file.hash
            ],
        )?;
        if n == 0 {
            return Err("Файл уже в очереди.".into());
        }
        let offline = view.online.get(id) != Some(&true);
        drop(view);
        if offline {
            self.wake.notify_one();
        }
        self.changed.notify_one();
        self.outbox.wake.notify_one();
        Ok(())
    }
    pub(super) async fn dispatch(self: Arc<Self>) {
        let mut jobs = tokio::task::JoinSet::new();
        loop {
            if jobs.len() < 3 {
                for task in self.outbox.ready(false).unwrap_or_default() {
                    if jobs.len() >= 3 {
                        break;
                    }
                    let peer = task
                        .pinned
                        .clone()
                        .unwrap_or_else(|| self.preferred(&task.row.id));
                    if self.view.lock().unwrap().online.get(&peer) != Some(&true) {
                        continue;
                    }
                    if self
                        .outbox
                        .db
                        .lock()
                        .unwrap()
                        .execute(
                            "UPDATE pending SET busy=1 WHERE key=? AND busy=0",
                            [&task.row.key],
                        )
                        .ok()
                        != Some(1)
                    {
                        continue;
                    }
                    let app = self.clone();
                    jobs.spawn(async move{
                        let key=task.row.key.clone();
                        let result=app.transmit(task,peer).await;
                        let db=app.outbox.db.lock().unwrap();
                        let saved=match result{
                            Ok(true)=>db.execute("DELETE FROM pending WHERE key=?",[&key]),
                            Ok(false)=>db.execute("UPDATE pending SET busy=0,attempt=attempt+1,retry=unixepoch()+min(90,4<<min(5,attempt)) WHERE key=?",[&key]),
                            Err(_)=>db.execute("UPDATE pending SET busy=0,error='Проверьте исходный файл. Если он изменился, удалите задачу и отправьте заново.' WHERE key=?",[&key])
                        };
                        if saved.is_err(){app.view.try_lock().map(|mut v|v.error="Не удалось обновить очередь.".into()).ok();}
                        app.changed.notify_one();
                    });
                }
            }
            tokio::select! {_=jobs.join_next(),if !jobs.is_empty()=>{},_=self.outbox.wake.notified()=>{},_=tokio::time::sleep(Duration::from_secs(3))=>{}}
        }
    }
    async fn transmit(self: &Arc<Self>, task: Task, id: String) -> ResultOf<bool> {
        let app = self.clone();
        let path = PathBuf::from(&task.row.path);
        let file = tokio::task::spawn_blocking(move || prepare(&app, &path)).await??;
        if file.hash != task.hash {
            return Err("Файл изменился".into());
        }
        let ep = self.endpoint.get().ok_or("Нет сети")?.clone();
        let addr = id.parse::<iroh::EndpointId>()?;
        let Ok(token) = self.begin(&id, file.name, file.size, false) else {
            return Ok(false);
        };
        // Do not move an interrupted send to another computer after consent.
        let result = self
            .control(token, async {
                let updated = self.outbox.db.lock().unwrap().execute(
                    "UPDATE pending SET pinned=? WHERE key=?",
                    params![id, task.row.key],
                )?;
                if updated != 1 {
                    return Err("Отменено".into());
                }
                if self.outbox.modern.lock().unwrap().contains(&id) {
                    let mut marker = u128::from_str_radix(&task.row.key, 16)?
                        .to_be_bytes()
                        .to_vec();
                    marker.extend_from_slice(&task.hash);
                    self.update(token, |job| job.marker = Some(marker));
                }
                self.send(token, ep, addr.into(), file.path).await
            })
            .await;
        let terminal = result.as_ref().err().is_none_or(|e| {
            matches!(
                e.to_string().as_str(),
                "Отклонено" | "Отменено" | "Ошибка приёма" | "Файл изменился"
            )
        });
        if terminal {
            self.end(token, result)
        } else {
            let mut view = self.view.lock().unwrap();
            view.active.retain(|j| j.token != token);
            view.online.insert(id, false);
            self.wake.notify_one();
        }
        Ok(terminal)
    }
}
