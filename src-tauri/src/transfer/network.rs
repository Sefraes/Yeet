use super::*;
use iroh::Watcher;

impl App {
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
            if relay_hint(&region).as_ref() == Some(relay) {
                return format!("{}@{}", ep.id(), region);
            }
        }
        String::new()
    }
    pub(super) fn route(&self, addr: EndpointAddr) -> EndpointAddr {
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

    pub(super) async fn dial(
        &self,
        ep: &Endpoint,
        addr: EndpointAddr,
        protocol: &[u8],
    ) -> ResultOf<Connection> {
        let id = addr.id;
        let hinted = self.route(addr);
        // Hints are short-lived. Retry by identity through N0 discovery, never
        // substitute our own home relay for the remote device's address.
        let has_hint = !hinted.is_empty();
        if has_hint {
            if let Ok(Ok(conn)) =
                timeout(Duration::from_secs(8), ep.connect(hinted, protocol)).await
            {
                return Ok(conn);
            }
        }
        // The peer's initial signed address may not be published yet.
        let conn = timeout(Duration::from_secs(16), async {
            let first = ep.connect(id, protocol).await;
            if first.is_ok() || has_hint {
                return first;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
            ep.connect(id, protocol).await
        })
        .await
        .map_err(|_| "Истекло время подключения к другу")?
        .map_err(|e| format!("Не удалось подключиться: {e}"))?;
        if has_hint {
            self.hints.lock().unwrap().remove(&id.to_string());
        }
        Ok(conn)
    }
    pub(super) async fn connect(&self, ep: &Endpoint, addr: EndpointAddr) -> ResultOf<Connection> {
        self.dial(ep, addr, PROTOCOL).await
    }
    pub async fn start(self: &Arc<Self>) -> ResultOf {
        let file = self.dir.join("identity.key");
        if !file.exists() {
            use std::io::Write;
            fs::File::create_new(&file)?.write_all(&rand::random::<[u8; 32]>())?
        }
        let key = SecretKey::from_bytes(&fs::read(file)?.try_into().map_err(|_| "Неверный ключ")?);
        let builder = || {
            Endpoint::builder(presets::N0)
                .secret_key(key.clone())
                .alpns(vec![
                    PROTOCOL.to_vec(),
                    library::CATALOG.to_vec(),
                    library::DATA.to_vec(),
                ])
        };
        // A host without usable UDP sockets can still use the authenticated relay.
        let (ep, relay_only) = match builder().bind().await {
            Ok(ep) => (ep, false),
            Err(_) => (builder().clear_ip_transports().bind().await?, true),
        };
        self.endpoint.set(ep.clone()).ok();
        {
            let mut view = self.view.lock().unwrap();
            view.id = ep.id().to_string();
            view.error.clear();
            view.relay_only = relay_only;
            view.relay = "connecting";
        }
        self.changed.notify_one();
        tokio::spawn(self.clone().schedule());
        tokio::spawn(self.clone().dispatch());
        tokio::spawn(self.clone().account_loop());
        let mut relays = ep.home_relay_status();
        let app = self.clone();
        tokio::spawn(async move {
            loop {
                let states = relays.get();
                let status = if states.iter().any(|r| r.is_connected()) {
                    "online"
                } else if states.iter().any(|r| r.is_protocol_incompatible()) {
                    "incompatible"
                } else if states.iter().any(|r| r.auth_denied_reason().is_some()) {
                    "denied"
                } else if states.iter().any(|r| r.last_error().is_some()) {
                    "unavailable"
                } else {
                    "connecting"
                };
                {
                    let mut view = app.view.lock().unwrap();
                    if view.relay != status {
                        view.relay = status;
                        app.changed.notify_one();
                        if status == "online" {
                            app.wake.notify_one();
                        }
                    }
                }
                if relays.updated().await.is_err() {
                    break;
                }
            }
        });
        let mut watcher = ep.watch_addr();
        let app = self.clone();
        tokio::spawn(async move {
            while watcher.updated().await.is_ok() {
                app.changed.notify_one();
                app.wake.notify_one();
            }
        });
        let app = self.clone();
        tokio::spawn(async move {
            loop {
                let ids: Vec<_> = app.view.lock().unwrap().contacts.keys().cloned().collect();
                for group in ids.chunks(8) {
                    let mut tasks = tokio::task::JoinSet::new();
                    for id in group.iter().cloned() {
                        let app = app.clone();
                        tasks.spawn(async move {
                            let probe = app.probe(&id, false).await;
                            let ok = probe.is_ok();
                            let status = match &probe {
                                Ok((_, _, _, route)) if route == "Relay" => "relay",
                                Ok((_, _, _, route)) if route == "P2P" => "direct",
                                Ok(_) => "connected",
                                Err(e) if e.to_string().starts_with("Истекло") => "timeout",
                                Err(e) if e.to_string().starts_with("Не удалось подключиться") => {
                                    "unreachable"
                                }
                                Err(_) => "handshake",
                            };
                            {
                                let mut view = app.view.lock().unwrap();
                                if !view.contacts.contains_key(&id) {
                                    return;
                                }
                                let changed = view.online.insert(id.clone(), ok) != Some(ok);
                                if changed || view.last_probe != status {
                                    view.last_probe = status;
                                    app.changed.notify_one();
                                }
                                if ok && changed {
                                    app.outbox.wake.notify_one();
                                }
                            }
                            if ok {
                                let _ = timeout(Duration::from_secs(36), app.refresh_catalog(&id))
                                    .await;
                            }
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
    pub(super) async fn listen(self: &Arc<Self>, ep: Endpoint) {
        while let Some(incoming) = ep.accept().await {
            let Ok(slot) = self.incoming.clone().try_acquire_owned() else {
                incoming.refuse();
                continue;
            };
            let app = self.clone();
            tokio::spawn(async move {
                let _slot = slot;
                if let Ok(Ok(conn)) =
                    timeout(Duration::from_secs(15), async { incoming.await }).await
                {
                    let id = conn.remote_id().to_string();
                    if !app.view.lock().unwrap().contacts.contains_key(&id) {
                        return;
                    }
                    if conn.alpn() != PROTOCOL {
                        let _ = app.serve(conn, id).await;
                        return;
                    }
                    if let Err(err) = app.receive(conn, id).await {
                        eprintln!("Yeet: входящий поток: {err}");
                    }
                }
            });
        }
    }
}
pub(super) fn relay_hint(region: &str) -> Option<iroh::RelayUrl> {
    if region.is_empty()
        || region.len() > 63
        || region.starts_with('-')
        || region.ends_with('-')
        || region.starts_with("lan-")
        || !region
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
    {
        return None;
    }
    format!("https://{region}.relay.n0.iroh.link./")
        .parse()
        .ok()
}
#[test]
fn relay_labels() {
    assert!(relay_hint("new-region-2").is_some());
    for r in [
        "", "-x", "lan-host", "a.b", "a/b", "x@evil", "x:80", "evil?",
    ] {
        assert!(relay_hint(r).is_none());
    }
}
pub(super) fn lan_hint(s: &str) -> Option<std::net::SocketAddrV4> {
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
