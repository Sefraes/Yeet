//! Only Auth, directory metadata and device proofs cross this boundary.
use super::*;
mod discord;
mod drive;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};
type Reply<T = Value> = Result<T, String>;
const UNAVAILABLE: &str =
    "Сервис аккаунтов временно недоступен. Личные передачи работают с сохранёнными друзьями.";
const EXPIRED: &str = "Войдите снова, чтобы обновить список друзей.";
const NO_PROFILE: &str = "Выберите имя пользователя.";
const VAULT_ERROR: &str = "Не удалось открыть защищённое хранилище системы.";

#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
pub struct Person {
    #[serde(default)]
    pub public_id: String,
    pub username: String,
    pub name: String,
    pub relation: String,
    pub devices: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct Account {
    pub public_id: String,
    pub rename_after: Option<String>,
    pub configured: bool,
    pub signed: bool,
    pub offline: bool,
    pub username: String,
    pub name: String,
    pub people: Vec<Person>,
    pub blocked: Vec<String>,
}
impl Account {
    pub(super) fn group(&self, id: &str) -> Option<&Person> {
        self.people
            .iter()
            .find(|p| p.relation == "friend" && p.devices.iter().any(|d| d == id))
    }
    fn devices(&self) -> BTreeMap<String, String> {
        let mut contacts = BTreeMap::new();
        for p in &self.people {
            if p.relation != "friend" {
                continue;
            }
            for id in &p.devices {
                if id.parse::<iroh::EndpointId>().is_ok() {
                    contacts.insert(id.clone(), format!("{} · @{}", p.name, p.username));
                }
            }
        }
        contacts
    }
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Form {
    email: String,
    password: String,
    username: String,
    name: String,
    code: String,
}
#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: String,
    expires_in: u64,
    user: User,
}
#[derive(Deserialize)]
struct User {
    #[serde(default)]
    app_metadata: Value,
    id: String,
    #[serde(default)]
    user_metadata: Value,
}
#[derive(Default)]
struct Session {
    access: String,
    uid: String,
    until: u64,
    bound: bool,
    discord: bool,
    metadata: Value,
}
pub(super) struct Accounts {
    base: String,
    key: String,
    client: reqwest::Client,
    session: tokio::sync::Mutex<Session>,
    #[cfg(test)]
    vault: Mutex<Option<String>>,
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn normalize(raw: &str) -> Reply<String> {
    let s = raw.trim().trim_start_matches('@').to_ascii_lowercase();
    if !(3..=24).contains(&s.len())
        || !s.as_bytes()[0].is_ascii_lowercase()
        || !s
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
    {
        return Err(
            "Начните с латинской буквы. Используйте 3–24 буквы, цифры или подчёркивания.".into(),
        );
    }
    Ok(s)
}
fn config() -> Option<(String, String)> {
    // Use build-time public configuration. No server secret or arbitrary URL
    // from a file next to the executable is accepted.
    let project = option_env!("YEET_SUPABASE_REF")?;
    let key = option_env!("YEET_SUPABASE_KEY")?;
    if project.len() != 20
        || !project
            .bytes()
            .all(|x| x.is_ascii_lowercase() || x.is_ascii_digit())
        || !key.starts_with("sb_publishable_")
    {
        return None;
    }
    Some((format!("https://{project}.supabase.co"), key.to_owned()))
}
impl Accounts {
    pub(super) fn new() -> ResultOf<Self> {
        let (base, key) = config().unwrap_or_default();
        Ok(Self {
            base,
            key,
            client: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(14))
                .build()?,
            session: Default::default(),
            #[cfg(test)]
            vault: Default::default(),
        })
    }
    pub(super) fn configured(&self) -> bool {
        !self.key.is_empty()
    }
    #[cfg(not(test))]
    fn credential(&self, write: Option<&str>) -> Reply<Option<String>> {
        let entry = keyring::Entry::new(
            "io.github.sefraes.yeet",
            self.base.trim_start_matches("https://"),
        )
        .map_err(|_| VAULT_ERROR)?;
        let result = match write {
            None => entry.get_password().map(Some),
            Some("") => entry.delete_credential().map(|_| None),
            Some(secret) => entry.set_password(secret).map(|_| None),
        };
        match result {
            Ok(v) => Ok(v),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(VAULT_ERROR.into()),
        }
    }
    #[cfg(test)]
    fn credential(&self, write: Option<&str>) -> Reply<Option<String>> {
        let mut slot = self.vault.lock().unwrap();
        if let Some(s) = write {
            *slot = (!s.is_empty()).then(|| s.to_owned())
        }
        Ok(slot.clone())
    }
    async fn post(&self, path: &str, bearer: &str, body: Value) -> Reply {
        let mut req = self
            .client
            .post(format!("{}{path}", self.base))
            .header("apikey", &self.key)
            .json(&body);
        if !bearer.is_empty() {
            req = req.bearer_auth(bearer)
        }
        let response = req.send().await.map_err(|_| UNAVAILABLE)?;
        let status = response.status().as_u16();
        let data = response.json::<Value>().await.unwrap_or(Value::Null);
        let code = data["error_code"]
            .as_str()
            .or(data["code"].as_str())
            .or(data["error"].as_str())
            .unwrap_or("");
        if (200..300).contains(&status) && data.get("error").is_none() {
            return Ok(data);
        }
        let msg = data["message"].as_str().unwrap_or("");
        Err(match (status, code) {
            (429, _) | (_, "rate_limit") => "Слишком много попыток. Попробуйте позже.",
            (_, "not_found") => "Пользователь не найден.",
            (_, "cooldown") => "Повторную заявку можно отправить через сутки.",
            _ if msg == "rename_cooldown" => "Имя пользователя можно менять раз в 7 дней.",
            _ if msg == "name_reserved" => "Имя временно зарезервировано прежним владельцем.",
            _ if msg == "immutable_username" => "На сервере ещё не включена смена имени.",
            (_, "23505") => "Это имя уже занято. Выберите другое.",
            (_, "23514") => "Проверьте имя и отображаемое имя.",
            (_, "email_not_confirmed") => "Подтвердите адрес электронной почты.",
            (_, "invalid_credentials") => "Неверная почта или пароль.",
            (_, "weak_password") => "Придумайте более надёжный пароль.",
            (_, "user_already_exists") => "Этот адрес уже зарегистрирован. Войдите в аккаунт.",
            (_, "otp_expired") => "Код недействителен или устарел.",
            (409, _) => "Это устройство уже связано с другим аккаунтом.",
            (_, _) if msg == "missing_profile" => NO_PROFILE,
            (401, _) | (_, "refresh_token_not_found" | "refresh_token_already_used") => EXPIRED,
            (_, _) if path.contains("refresh_token") && status == 400 => EXPIRED,
            (400, _) if path.contains("signup") => {
                "Проверьте почту и пароль. Возможно, отправка писем ещё не настроена."
            }
            (400, _) if path.contains("verify") => "Проверьте код из письма.",
            (403, _) => "Доступ запрещён. Проверьте почту и время на устройстве.",
            _ => UNAVAILABLE,
        }
        .to_owned())
    }
    async fn rpc(&self, s: &Session, op: &str, target: &str, display: &str) -> Reply {
        self.post(
            "/rest/v1/rpc/yeet_social",
            &s.access,
            json!({"op":op,"target":target,"display":display}),
        )
        .await
    }
    async fn bind(&self, s: &mut Session, ep: &Endpoint) -> Reply<()> {
        let endpoint = ep.id().to_string();
        let timestamp = now();
        let message = format!("yeet-bind-v1|{}|{endpoint}|{timestamp}", s.uid);
        let signature = STANDARD.encode(ep.secret_key().sign(message.as_bytes()).to_bytes());
        let reply = self
            .post(
                "/functions/v1/bind-device",
                &s.access,
                json!({"endpoint":endpoint,"timestamp":timestamp,"signature":signature}),
            )
            .await?;
        if reply["bound"] != true {
            return Err(UNAVAILABLE.into());
        }
        s.bound = true;
        Ok(())
    }
}
impl App {
    fn account_cache(&self) -> PathBuf {
        self.dir.join("account.json")
    }
    fn apply_directory(&self, new: Account) -> Reply<()> {
        let mut v = self.view.lock().unwrap();
        if v.account == new {
            return Ok(());
        }
        let mut rules = v.restrictions.clone();
        for p in &new.people {
            if p.public_id.is_empty() || p.relation != "friend" {
                continue;
            }
            // Migrate old per-handle rules while the previous directory is available.
            let previous = p
                .devices
                .iter()
                .find_map(|id| v.account.group(id))
                .unwrap_or(p);
            for nick in [&previous.username, &p.username] {
                if let Some(denied) = rules.remove(&format!("@{nick}")) {
                    let entry = rules.entry(format!("user:{}", p.public_id)).or_default();
                    entry.extend(denied);
                    entry.sort();
                    entry.dedup();
                }
            }
        }
        if rules != v.restrictions {
            save(
                self.dir.join("restrictions.json"),
                &serde_json::to_vec(&rules).unwrap(),
            )
            .map_err(|_| "Не удалось сохранить ограничения")?;
            v.restrictions = rules;
        }
        let before = v.account.devices();
        let after = new.devices();
        let mut legacy = v.contacts.clone();
        legacy.retain(|d, _| !before.contains_key(d) && !after.contains_key(d));
        let changed = before != after;
        if changed {
            save(
                self.dir.join("friends.json"),
                &serde_json::to_vec(&legacy).unwrap(),
            )
            .map_err(|_| "Не удалось сохранить друзей.")?;
        }
        legacy.extend(after);
        let revoked: Vec<_> = v
            .contacts
            .keys()
            .filter(|d| !legacy.contains_key(*d))
            .cloned()
            .collect();
        for id in &revoked {
            v.online.remove(id);
            for j in v.active.iter().filter(|j| j.peer == *id) {
                j.mode.as_ref().unwrap().send_replace(Mode::Cancel);
            }
        }
        v.contacts = legacy;
        v.account = new;
        let ids = v
            .contacts
            .keys()
            .filter(|id| !v.latest.contains_key(*id))
            .cloned()
            .collect::<Vec<_>>();
        for id in ids {
            if id.parse::<iroh::EndpointId>().is_err() {
                continue;
            }
            if let Ok(rows) = history(&self.dir, &id) {
                if let Some(row) = rows.last() {
                    v.latest.insert(id.clone(), row.key);
                }
            }
            if let Ok(pic) = fs::read(self.dir.join("avatars").join(format!("{id}.jpg"))) {
                v.pictures.insert(id, digest(&pic));
            }
        }
        drop(v);
        for id in revoked {
            let _ = self.library.forget(&id);
            self.outbox.revoke(&id);
        }
        if changed {
            self.wake.notify_one();
        }
        self.changed.notify_one();
        Ok(())
    }
    fn clear_login(&self, s: &mut Session) -> Reply<()> {
        self.accounts.credential(Some(""))?;
        self.library.reset_access();
        self.view.lock().unwrap().drive = Value::Null;
        *s = Session::default();
        self.apply_directory(Account {
            configured: true,
            ..Default::default()
        })?;
        let _ = fs::remove_file(self.account_cache());
        Ok(())
    }
    fn remember(&self, s: &mut Session, raw: Value) -> Reply<()> {
        let token: Tokens = serde_json::from_value(raw).map_err(|_| UNAVAILABLE)?;
        let owner = self.dir.join("account-owner");
        let account = format!("{}|{}", self.accounts.base, token.user.id);
        if owner.exists() && fs::read_to_string(&owner).ok().as_deref() != Some(&account) {
            return Err("Этот профиль компьютера связан с другой учётной записью YEET.".into());
        }
        self.accounts.credential(Some(&token.refresh_token))?;
        *s = Session {
            access: token.access_token,
            uid: token.user.id,
            until: now() + token.expires_in.saturating_sub(90),
            discord: token.user.app_metadata["provider"] == "discord"
                || token.user.app_metadata["providers"]
                    .as_array()
                    .is_some_and(|p| p.iter().any(|v| v == "discord")),
            metadata: token.user.user_metadata,
            bound: false,
        };
        Ok(())
    }
    pub async fn account_op(&self, op: &str, form: Form) -> Reply {
        let a = &self.accounts;
        if !a.configured() {
            return Err("Сервис аккаунтов не подключён к этой сборке.".into());
        }
        let oauth = if op == "discord" {
            if !a.session.lock().await.uid.is_empty() {
                return Err("Вы уже вошли в аккаунт.".into());
            }
            Some(a.discord_login().await?)
        } else {
            None
        };
        let mut s = a.session.lock().await;
        if let Some(raw) = oauth {
            if !s.uid.is_empty() {
                return Err("Вы уже вошли в аккаунт.".into());
            }
            self.remember(&mut s, raw)?;
            s.discord = true;
        }
        if op == "logout" {
            let access = s.access.clone();
            self.clear_login(&mut s)?;
            if !access.is_empty() {
                let _ = a
                    .post("/auth/v1/logout?scope=local", &access, json!({}))
                    .await;
            }
            return Ok(Value::Null);
        }
        if matches!(op, "signup" | "login" | "verify") {
            if !s.uid.is_empty() {
                return Err("Вы уже вошли в аккаунт.".into());
            }
            let email = form.email.trim();
            let raw = match op {
                "signup" => {
                    let nick = normalize(&form.username)?;
                    if form.password.chars().count() < 10 {
                        return Err("Используйте пароль от 10 символов.".into());
                    }
                    let raw=a.post("/auth/v1/signup","",json!({"email":email,"password":form.password,"data":{"username":nick,"display_name":form.name.trim()}})).await?;
                    if raw.get("access_token").is_none() {
                        return Ok(json!({"verify":true}));
                    }
                    raw
                }
                "verify" => {
                    a.post(
                        "/auth/v1/verify",
                        "",
                        json!({"email":email,"token":form.code.trim(),"type":"signup"}),
                    )
                    .await?
                }
                _ => {
                    a.post(
                        "/auth/v1/token?grant_type=password",
                        "",
                        json!({"email":email,"password":form.password}),
                    )
                    .await?
                }
            };
            self.remember(&mut s, raw)?;
        }
        if s.until <= now() {
            let Some(refresh) = a.credential(None)? else {
                return if op == "sync" {
                    Ok(Value::Null)
                } else {
                    Err(EXPIRED.into())
                };
            };
            if !self.view.lock().unwrap().account.signed {
                if let Ok(bytes) = fs::read(self.account_cache()) {
                    if let Ok(mut account) = serde_json::from_slice::<Account>(&bytes) {
                        account.offline = true;
                        self.apply_directory(account)?;
                    }
                }
            }
            match a
                .post(
                    "/auth/v1/token?grant_type=refresh_token",
                    "",
                    json!({"refresh_token":refresh}),
                )
                .await
            {
                Ok(raw) => self.remember(&mut s, raw)?,
                Err(e) => {
                    if e == EXPIRED {
                        self.clear_login(&mut s)?;
                    }
                    return Err(e);
                }
            }
        }
        let action = match op {
            "login" | "signup" | "verify" | "discord" | "sync" => "sync",
            "profile" | "find" | "request" | "accept" | "decline" | "remove" | "block"
            | "unblock" => op,
            _ => return Err("Неизвестное действие.".into()),
        };
        let target = if action == "sync" {
            String::new()
        } else {
            normalize(&form.username)?
        };
        let response = a.rpc(&s, action, &target, form.name.trim()).await;
        if action == "find" {
            return response;
        }
        let raw = match response {
            Err(e) if e == NO_PROFILE && action == "sync" => {
                if s.discord {
                    self.apply_directory(Account {
                        configured: true,
                        signed: true,
                        ..Default::default()
                    })?;
                    return Ok(json!({"setup":true}));
                }
                let name = s.metadata["display_name"].as_str().unwrap_or("");
                let username = s.metadata["username"].as_str().unwrap_or("");
                a.rpc(&s, "profile", username, name).await
            }
            other => other,
        };
        let mut account: Account = match raw {
            Ok(data) => serde_json::from_value(data).map_err(|_| UNAVAILABLE)?,
            Err(e) => {
                if !self.view.lock().unwrap().account.signed {
                    self.apply_directory(Account {
                        configured: true,
                        signed: true,
                        offline: e == UNAVAILABLE,
                        ..Default::default()
                    })?;
                }
                if e == EXPIRED {
                    s.until = 0;
                }
                return Err(e);
            }
        };
        if !s.bound {
            let ep = self
                .endpoint
                .get()
                .ok_or("Подключаемся. Повторите через несколько секунд.")?;
            if let Err(e) = a.bind(&mut s, ep).await {
                if !self.view.lock().unwrap().account.signed {
                    self.apply_directory(Account {
                        configured: true,
                        signed: true,
                        offline: true,
                        ..Default::default()
                    })?
                }
                return Err(e);
            }
            save(
                self.dir.join("account-owner"),
                format!("{}|{}", a.base, s.uid).as_bytes(),
            )
            .map_err(|_| VAULT_ERROR)?;
        }
        account.signed = true;
        account.configured = true;
        account.offline = false;
        if account != self.view.lock().unwrap().account {
            self.apply_directory(account.clone())?;
            save(self.account_cache(), &serde_json::to_vec(&account).unwrap())
                .map_err(|_| "Настройки не сохранены.")?;
        }
        Ok(Value::Null)
    }
    pub(super) async fn account_loop(self: Arc<Self>) {
        if !self.accounts.configured() {
            return;
        }
        loop {
            if let Err(e) = self.account_op("sync", Form::default()).await {
                let mut v = self.view.lock().unwrap();
                if e == UNAVAILABLE && v.account.signed && !v.account.offline {
                    v.account.offline = true;
                    self.changed.notify_one();
                }
            }
            {
                let mut v = self.view.lock().unwrap();
                if !v.session_ready {
                    v.session_ready = true;
                    self.changed.notify_one();
                }
            }
            if self.view.lock().unwrap().account.signed {
                if self.drive("sync", Value::Null).await.is_err() {
                    self.view.lock().unwrap().drive["unavailable"] = json!(true);
                    self.changed.notify_one();
                }
            }
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    }
    pub fn preferred(&self, id: &str) -> String {
        let v = self.view.lock().unwrap();
        v.account
            .group(id)
            .and_then(|p| p.devices.iter().find(|d| v.online.get(*d) == Some(&true)))
            .cloned()
            .unwrap_or_else(|| id.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn rename_keeps_restrictions_and_history() -> ResultOf {
        let dir = tempfile::tempdir()?;
        let app = App::new(dir.path().join("me"), dir.path().join("downloads"))?;
        let device = SecretKey::from_bytes(&[88; 32]).public().to_string();
        let mut directory: Account = serde_json::from_value(json!({
            "people":[{"username":"old","name":"A","relation":"friend","devices":[device]}]
        }))?;
        app.apply_directory(directory.clone())?;
        app.record(&device, "history".into(), false, 1, false)?;
        app.permission(&device, "chat".into(), false)?;
        directory.people[0].public_id = "same-account".into();
        directory.people[0].username = "renamed".into();
        app.apply_directory(directory.clone())?;
        assert!(app.restricted(&device, "chat"));
        assert!(!app.restricted(&device, "files"));
        assert_eq!(app.conversation(&device)?[0].text, "history");
        directory.people[0].username = "another".into();
        app.apply_directory(directory)?;
        assert!(app.restricted(&device, "chat"));
        Ok(())
    }

    #[test]
    fn username_rules() {
        assert_eq!(normalize(" @Alex_42 ").unwrap(), "alex_42");
        for bad in ["ab", "8alex", "a b", "a/b", "a@b", "user\nadmin"] {
            assert!(normalize(bad).is_err());
        }
    }
    #[tokio::test]
    async fn auth_signup_login_refresh_offline_and_logout() -> ResultOf {
        let dir = tempfile::tempdir()?;
        let tcp = TcpListener::bind("127.0.0.1:0").await?;
        let mut app = App::new(dir.path().join("me"), dir.path().join("downloads"))?;
        let account = &mut Arc::get_mut(&mut app).unwrap().accounts;
        account.base = format!("http://{}", tcp.local_addr()?);
        account.key = "sb_publishable_test".into();
        account.client = reqwest::Client::builder().no_proxy().build()?;
        let ep = Endpoint::bind(presets::Minimal).await?;
        app.endpoint.set(ep.clone()).unwrap();
        let other = SecretKey::from_bytes(&[2; 32]).public().to_string();
        let legacy = SecretKey::from_bytes(&[3; 32]).public().to_string();
        app.contact(legacy.clone(), Some("Старый друг".into()))?;
        let friend = other.clone();
        let server = tokio::spawn(async move {
            let mut made = false;
            let sessions = json!({"access_token":"access","refresh_token":"renew","expires_in":3600,"user":{"id":"uid","user_metadata":{"username":"alice","display_name":"Alice"}}});
            let profile = json!({"username":"alice","name":"Alice","people":[{"username":"bob","name":"Bob","relation":"friend","devices":[friend]}],"blocked":[]});
            for route in [
                "signup",
                "verify",
                "yeet_social",
                "yeet_social",
                "bind-device",
                "logout",
                "password",
                "password",
                "yeet_social",
                "bind-device",
                "refresh_token",
                "yeet_social",
                "bind-device",
                "logout",
            ] {
                let (mut sock, _) = tcp.accept().await.unwrap();
                let mut raw = vec![];
                while !raw.ends_with(b"\r\n\r\n") {
                    raw.push(sock.read_u8().await.unwrap());
                }
                let header = String::from_utf8(raw).unwrap().to_lowercase();
                assert!(header.lines().next().unwrap().contains(route));
                let n = header
                    .lines()
                    .find_map(|s| s.strip_prefix("content-length: "))
                    .unwrap()
                    .parse::<usize>()
                    .unwrap();
                let mut data = vec![0; n];
                sock.read_exact(&mut data).await.unwrap();
                let body: Value = serde_json::from_slice(&data).unwrap();
                let (status, result) = match route {
                    "signup" => (200, json!({"id":"uid"})),
                    "verify" => {
                        assert_eq!(body["token"], "123456");
                        (200, sessions.clone())
                    }
                    "password" if body["password"] == "bad" => {
                        (400, json!({"error_code":"invalid_credentials"}))
                    }
                    "password" => (200, sessions.clone()),
                    "refresh_token" => {
                        assert_eq!(body["refresh_token"], "renew");
                        (200, sessions.clone())
                    }
                    "bind-device" => {
                        assert!(header.contains("bearer access"));
                        assert_eq!(body["endpoint"], ep.id().to_string());
                        assert_eq!(ep.id().to_string().len(), 64);
                        let signature = iroh::Signature::from_bytes(
                            STANDARD
                                .decode(body["signature"].as_str().unwrap())
                                .unwrap()
                                .as_slice()
                                .try_into()
                                .unwrap(),
                        );
                        ep.id()
                            .verify(
                                format!("yeet-bind-v1|uid|{}|{}", ep.id(), body["timestamp"])
                                    .as_bytes(),
                                &signature,
                            )
                            .unwrap();
                        (200, json!({"bound":true}))
                    }
                    "yeet_social" if !header.contains("bearer access") => panic!(),
                    "yeet_social"
                        if body["op"] == "sync" && !std::mem::replace(&mut made, true) =>
                    {
                        (400, json!({"message":"missing_profile"}))
                    }
                    "yeet_social" => (200, profile.clone()),
                    _ => (200, json!({})),
                };
                let body = result.to_string();
                sock.write_all(format!("HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
            }
        });
        let form = || Form {
            email: "a@example.invalid".into(),
            password: "example123456".into(),
            username: "alice".into(),
            name: "Alice".into(),
            code: "123456".into(),
        };
        assert_eq!(app.account_op("signup", form()).await?["verify"], true);
        app.account_op("verify", form()).await?;
        assert!(app.friend(&other).is_ok());
        app.account_op("logout", Form::default()).await?;
        assert!(app.friend(&other).is_err() && app.friend(&legacy).is_ok());
        let mut bad = form();
        bad.password = "bad".into();
        assert!(app.account_op("login", bad).await.is_err());
        app.account_op("login", form()).await?;
        *app.accounts.session.lock().await = Session::default();
        app.account_op("sync", Form::default()).await?;
        assert!(!fs::read_to_string(app.account_cache())?.contains("renew"));
        app.account_op("logout", Form::default()).await?;
        server.await?;
        assert!(app.accounts.credential(None)?.is_none());
        Ok(())
    }
}
