use super::*;
use tauri::http::{Request as HttpRequest, Response};
use tokio::sync::watch;

const BLOCK: u64 = 256 * 1024;
const OFFLINE: &str = "Источник недоступен или доступ отозван.";
#[derive(Default)]
struct Buffer {
    block: Option<(u64, Vec<u8>)>,
    source: Option<(String, Connection)>,
}
pub(super) struct Session {
    token: String,
    id: String,
    hash: Hash,
    size: u64,
    mime: &'static str,
    cancel: watch::Sender<bool>,
    budget: watch::Sender<u64>,
    buffer: tokio::sync::Mutex<Buffer>,
}
fn mime(name: &str) -> Option<&'static str> {
    Some(
        match name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "txt" | "log" | "csv" | "md" => "text/plain",
            "mp4" | "m4v" => "video/mp4",
            "webm" => "video/webm",
            "mp3" => "audio/mpeg",
            "wav" => "audio/wav",
            "flac" => "audio/flac",
            "ogg" => "audio/ogg",
            "m4a" => "audio/mp4",
            _ => return None,
        },
    )
}
impl App {
    pub fn start_preview(&self, id: &str, index: usize) -> ResultOf<(String, String, u64)> {
        let o = self.remote_offer(id)?;
        let e = o.manifest.files.get(index).ok_or("Нет файла")?;
        let hash = e.hash.ok_or("Выберите файл")?;
        let mime = mime(if index == 0 {
            &o.manifest.name
        } else {
            &e.path
        })
        .ok_or("Предпросмотр формата недоступен")?;
        if e.size == 0 {
            return Err("Пустой файл".into());
        }
        if mime.starts_with("image/") && e.size > 8 * PIECE {
            return Err("Для просмотра большого изображения скачайте файл.".into());
        }
        let token = format!("{:032x}", rand::random::<u128>());
        let session = Arc::new(Session {
            token: token.clone(),
            id: id.into(),
            hash,
            size: e.size,
            mime,
            budget: watch::channel(4 * PIECE).0,
            cancel: watch::channel(false).0,
            buffer: Default::default(),
        });
        let mut slot = self.library.preview.lock().unwrap();
        if self.installing.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("Установка обновления".into());
        }
        if let Some(old) = slot.replace(session) {
            old.cancel.send_replace(true);
        }
        self.changed.notify_one();
        Ok((token, mime.into(), e.size))
    }
    pub fn stop_preview(&self, token: &str) {
        let mut slot = self.library.preview.lock().unwrap();
        if slot.as_ref().is_some_and(|s| s.token == token) {
            slot.take().unwrap().cancel.send_replace(true);
            self.changed.notify_one();
        }
    }
    pub fn preview_budget(&self, token: &str, more: bool) -> u64 {
        let slot = self.library.preview.lock().unwrap();
        let Some(s) = slot.as_ref().filter(|s| s.token == token) else {
            return 0;
        };
        if more {
            s.budget.send_replace(4 * PIECE);
        }
        *s.budget.borrow()
    }
    fn preview_peers(&self, s: &Session) -> ResultOf<Vec<String>> {
        let mut peers = vec![];
        for (peer, o, _) in self.library.offers()?.iter() {
            if o.id() == s.id && self.library.allowed(o, peer, false) && self.friend(peer).is_ok() {
                peers.push(peer.clone());
            }
        }
        if peers.is_empty() {
            return Err(OFFLINE.into());
        }
        Ok(peers)
    }
    async fn preview_block(&self, s: &Session, start: u64, buf: &mut Buffer) -> ResultOf<Vec<u8>> {
        let mut peers = self.preview_peers(s)?;
        peers.sort_by_key(|p| !buf.source.as_ref().is_some_and(|(id, _)| id == p));
        let end = (start + if s.mime == "text/plain" { 65536 } else { BLOCK }).min(s.size);
        let ep = self.endpoint.get().ok_or(OFFLINE)?;
        for peer in peers.into_iter().take(4) {
            let response = timeout(Duration::from_secs(12), async {
                let conn = match buf.source.take() {
                    Some((id, c)) if id == peer && c.close_reason().is_none() => c,
                    _ => {
                        self.dial(ep, peer.parse::<iroh::EndpointId>()?.into(), DATA)
                            .await?
                    }
                };
                self.throttle_download((end - start) as usize).await;
                let ranges =
                    ChunkRanges::from(ChunkNum(start / 1024)..ChunkNum(end.div_ceil(1024)));
                let data = fetch_range(
                    conn.clone(),
                    GetRequest::blob_ranges(s.hash, ranges),
                    s.size,
                    end - start,
                )
                .await?;
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>((conn, data))
            })
            .await;
            if let Ok(Ok((conn, data))) = response {
                if !self.preview_peers(s)?.contains(&peer) {
                    return Err(OFFLINE.into());
                }
                buf.source = Some((peer, conn));
                return Ok(data);
            }
        }
        Err(OFFLINE.into())
    }
    pub async fn preview_range(
        &self,
        token: &str,
        offset: u64,
        last: Option<u64>,
    ) -> ResultOf<(&'static str, u64, Vec<u8>)> {
        let s = self
            .library
            .preview
            .lock()
            .unwrap()
            .as_ref()
            .filter(|s| s.token == token)
            .cloned()
            .ok_or(OFFLINE)?;
        if offset >= s.size
            || last.is_some_and(|l| l < offset)
            || (s.mime == "text/plain" && offset != 0)
        {
            return Err("Неверный диапазон".into());
        }
        let mut cancel = s.cancel.subscribe();
        tokio::select! {
            biased;
            _=cancel.wait_for(|b|*b)=>Err("Просмотр закрыт".into()),
            res=async{
                let mut buf=s.buffer.lock().await;
                self.preview_peers(&s)?;
                let start=offset/BLOCK*BLOCK;
                if !buf.block.as_ref().is_some_and(|(n,_)|*n==start){
                    let media=s.mime.starts_with("video/")||s.mime.starts_with("audio/");
                    if media{
                        let mut budget=s.budget.subscribe();
                        budget.wait_for(|b|*b>0).await?;
                    }
                    let data=self.preview_block(&s,start,&mut buf).await?;
                    if media{s.budget.send_modify(|b|*b=b.saturating_sub(data.len() as u64));}
                    buf.block=Some((start,data));
                }
                let data=&buf.block.as_ref().unwrap().1;
                let end=last.unwrap_or(s.size-1).min(s.size-1)+1;
                Ok((s.mime,s.size,data[(offset-start) as usize..(end-start).min(data.len() as u64) as usize].to_vec()))
            }=>res
        }
    }
    pub async fn preview_response(&self, request: HttpRequest<Vec<u8>>) -> Response<Vec<u8>> {
        let token = request.uri().path().trim_start_matches('/');
        let range = request
            .headers()
            .get("range")
            .and_then(|h| h.to_str().ok())
            .unwrap_or("bytes=0-");
        if let Some((a, b)) = range.strip_prefix("bytes=").and_then(|r| r.split_once('-'))
            && let Ok(start) = a.parse::<u64>()
            && (b.is_empty() || b.parse::<u64>().is_ok())
            && let Ok((mime, size, data)) = self.preview_range(token, start, b.parse().ok()).await
            && (mime.starts_with("audio/") || mime.starts_with("video/"))
        {
            return Response::builder()
                .status(206)
                .header("Content-Type", mime)
                .header("Accept-Ranges", "bytes")
                .header(
                    "Content-Range",
                    format!("bytes {start}-{}/{size}", start + data.len() as u64 - 1),
                )
                .header("Content-Length", data.len())
                .header("Cache-Control", "no-store")
                .header("X-Content-Type-Options", "nosniff")
                .body(data)
                .unwrap();
        }
        Response::builder().status(416).body(vec![]).unwrap()
    }
}
