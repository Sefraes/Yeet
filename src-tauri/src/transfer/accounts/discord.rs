use super::{Accounts, Reply, UNAVAILABLE, json};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use rand::{RngCore, rngs::OsRng};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::{Duration, timeout},
};
const HOST: &str = "127.0.0.1:47831";
fn random() -> String {
    let mut data = [0; 32];
    OsRng.fill_bytes(&mut data);
    B64.encode(data)
}
fn challenge(v: &str) -> String {
    B64.encode(Sha256::digest(v.as_bytes()))
}
#[cfg(windows)]
fn open(url: &str) -> bool {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: isize,
            op: *const u16,
            file: *const u16,
            params: *const u16,
            dir: *const u16,
            show: i32,
        ) -> isize;
    }
    let file: Vec<_> = url.encode_utf16().chain([0]).collect();
    let null = std::ptr::null();
    // Only the HTTPS URL constructed from the compiled project ID is opened.
    unsafe { ShellExecuteW(0, null, file.as_ptr(), null, null, 1) > 32 }
}
#[cfg(not(windows))]
fn open(url: &str) -> bool {
    std::process::Command::new(if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "xdg-open"
    })
    .arg(url)
    .status()
    .is_ok_and(|s| s.success())
}
fn parse(head: &str, path: &str) -> Option<Reply<String>> {
    let mut lines = head.lines();
    let (route, query) = lines
        .next()?
        .strip_prefix("GET ")?
        .split_once(' ')?
        .0
        .split_once('?')?;
    if route != path
        || !lines.any(|l| {
            l.split_once(':')
                .is_some_and(|(k, v)| k.eq_ignore_ascii_case("host") && v.trim() == HOST)
        })
    {
        return None;
    }
    let mut code = None;
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=')?;
        if key == "error" {
            return Some(Err("Вход через Discord отменён или отклонён.".into()));
        }
        if key == "code" {
            if code.is_some()
                || value.is_empty()
                || value.len() > 512
                || !value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
            {
                return None;
            }
            code = Some(value.to_owned());
        }
    }
    code.map(Ok)
}
async fn receive(stream: &mut TcpStream, path: &str) -> Option<Reply<String>> {
    let mut buf = [0; 8192];
    let mut n = 0;
    loop {
        let count = stream.read(&mut buf[n..]).await.ok()?;
        if count == 0 {
            return None;
        }
        n += count;
        if buf[..n].windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let result = parse(std::str::from_utf8(&buf[..n]).ok()?, path);
    let response = if result.is_some() {
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\nВернитесь в YEET. Эту вкладку можно закрыть."
    } else {
        "HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n"
    };
    let _ = stream.write_all(response.as_bytes()).await;
    result
}
impl Accounts {
    pub(super) async fn discord_login(&self) -> Reply {
        let listener = TcpListener::bind(HOST)
            .await
            .map_err(|_| "Окно входа уже открыто или адрес занят. Повторите попытку позже.")?;
        let path = format!("/yeet/discord/{}", random());
        let verifier = random();
        let mut url = reqwest::Url::parse(&format!("{}/auth/v1/authorize", self.base))
            .map_err(|_| UNAVAILABLE)?;
        url.query_pairs_mut()
            .append_pair("provider", "discord")
            .append_pair("redirect_to", &format!("http://{HOST}{path}"))
            .append_pair("code_challenge", &challenge(&verifier))
            .append_pair("code_challenge_method", "s256");
        if !open(url.as_str()) {
            return Err("Не удалось открыть браузер.".into());
        }
        let code = timeout(Duration::from_secs(180), async {
            loop {
                let (mut socket, _) = listener.accept().await.map_err(|_| UNAVAILABLE)?;
                if let Ok(Some(outcome)) =
                    timeout(Duration::from_secs(3), receive(&mut socket, &path)).await
                {
                    return outcome;
                }
            }
        })
        .await
        .map_err(|_| "Время ожидания Discord истекло. Попробуйте войти снова.")??;
        drop(listener);
        self.post(
            "/auth/v1/token?grant_type=pkce",
            "",
            json!({"auth_code":code,"code_verifier":verifier}),
        )
        .await
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pkce_rfc7636() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_ne!(random(), random());
    }
    #[tokio::test]
    async fn callback() {
        let req = format!("GET /nonce?code=abc-123 HTTP/1.1\r\nHost: {HOST}\r\n\r\n");
        assert!(parse(&req, "/wrong").is_none());
        assert!(parse(&req.replace(HOST, "evil.example"), "/nonce").is_none());
        assert!(parse(&req.replace("code=", "code=x&code="), "/nonce").is_none());
        assert!(
            parse(&req.replace("code=", "error="), "/nonce")
                .unwrap()
                .is_err()
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        client.write_all(req.as_bytes()).await.unwrap();
        let (mut socket, _) = listener.accept().await.unwrap();
        assert_eq!(
            receive(&mut socket, "/nonce").await.unwrap().unwrap(),
            "abc-123"
        );
    }
}
