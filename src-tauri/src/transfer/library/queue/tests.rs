use super::*;
use iroh::address_lookup::memory::MemoryLookup;
use std::sync::atomic::Ordering::Relaxed;

async fn node(dir: &Path, name: &str, lookup: &MemoryLookup) -> ResultOf<Arc<App>> {
    let app = App::new(dir.join(name), dir.join(format!("received-{name}")))?;
    let ep = Endpoint::builder(presets::Minimal)
        .secret_key(SecretKey::from_bytes(&[name.as_bytes()[0]; 32]))
        .address_lookup(lookup.clone())
        .alpns(vec![DATA.to_vec(), CATALOG.to_vec(), PROTOCOL.to_vec()])
        .bind()
        .await?;
    let port = ep
        .bound_sockets()
        .into_iter()
        .find(|s| s.is_ipv4())
        .unwrap()
        .port();
    lookup
        .add_endpoint_info(EndpointAddr::new(ep.id()).with_ip_addr(([127, 0, 0, 1], port).into()));
    app.view.lock().unwrap().id = ep.id().to_string();
    app.endpoint.set(ep.clone()).unwrap();
    let server = app.clone();
    tokio::spawn(async move {
        server.listen(ep).await;
    });
    Ok(app)
}
async fn shutdown(nodes: &[&Arc<App>]) {
    for app in nodes {
        app.endpoint.get().unwrap().close().await;
    }
    for _ in 0..100 {
        if nodes.iter().all(|app| Arc::strong_count(app) == 1) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
fn key(app: &App) -> String {
    app.endpoint.get().unwrap().id().to_string()
}
fn pair(a: &App, b: &App) -> ResultOf {
    a.contact(key(b), Some("friend".into()))?;
    b.contact(key(a), Some("friend".into()))?;
    Ok(())
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn signed_folder_swarm_restart_and_failover() -> ResultOf {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let lookup = MemoryLookup::new();
    let a = node(dir, "a", &lookup).await?;
    let b = node(dir, "b", &lookup).await?;
    let c = node(dir, "c", &lookup).await?;
    let outsider = node(dir, "x", &lookup).await?;
    pair(&a, &b)?;
    pair(&a, &c)?;
    pair(&b, &c)?;
    pair(&a, &outsider)?;
    let root = dir.join("Папка");
    fs::create_dir_all(root.join("empty"))?;
    let bytes = (0..PIECE * 9 + 237)
        .map(|i| (i % 251) as u8)
        .collect::<Vec<_>>();
    fs::write(root.join("x.bin"), &bytes)?;
    fs::write(root.join("zero"), [])?;
    assert!(a.publish(a.dir.clone(), vec![key(&b)]).is_err());
    a.publish(root.clone(), vec![key(&b), key(&c)])?;
    let (offer, path, _) = a.library.seeds()?.last().unwrap().clone();
    assert_eq!(path, root.canonicalize()?);
    let id = offer.id();
    let hash = Hash::from(blake3::hash(&bytes));
    assert_eq!(a.library.catalog(&key(&outsider), None)?, b"[]");
    let conn = outsider
        .dial(
            outsider.endpoint.get().unwrap(),
            key(&a).parse::<iroh::EndpointId>()?.into(),
            DATA,
        )
        .await?;
    assert!(fetch(conn, hash, bytes.len() as u64, 0).await.is_err());
    let mut bad = offer.clone();
    bad.manifest.name = "changed".into();
    assert!(bad.verify(&key(&b), &key(&a)).is_err());
    bad.manifest.files[1].path = "../escape".into();
    assert!(bad.manifest.validate().is_err());
    b.refresh_catalog(&key(&a)).await?;
    assert!(b.library.claim()?.is_none());
    assert!(!b.folder.exists());
    a.view.lock().unwrap().drive = serde_json::json!({"participate":true});
    b.library_action(&id, "download", true)?;
    let task = b.library.claim()?.unwrap();
    assert!(b.download(&task).await?);
    assert_eq!(fs::read(b.folder.join("Папка/x.bin"))?, bytes);
    assert!(b.folder.join("Папка/empty").is_dir());
    assert_eq!(a.library.sync_body()?["days"][0]["sent"], bytes.len());
    a.view.lock().unwrap().drive = serde_json::json!({"participate":false});
    c.refresh_catalog(&key(&a)).await?;
    c.refresh_catalog(&key(&b)).await?;
    assert_eq!(c.library.offers()?.len(), 2);
    c.library_action(&id, "download", false)?;
    let task = c.library.claim()?.unwrap();
    a.library.served.store(0, Relaxed);
    a.limit.store(2 * PIECE, Relaxed);
    b.limit.store(2 * PIECE, Relaxed);
    {
        let run = c.download(&task);
        tokio::pin!(run);
        tokio::select! {
            result=&mut run=>panic!("expected interruption, got {result:?}"),
            result=timeout(Duration::from_secs(15),async{
                while c.library_items().unwrap()[0].done<PIECE*3 {tokio::time::sleep(Duration::from_millis(25)).await}
            })=>result?,
        }
    }
    assert!(a.library.served.load(Relaxed) > 0 && b.library.served.load(Relaxed) > 0);
    let saved = c.library.saved(&task, 2)?;
    assert!(saved.len() >= 3);
    let partial = c
        .folder
        .join(".yeet-parts")
        .join(format!("{id}.data"))
        .join("x.bin");
    {
        use std::io::{Seek, Write};
        let mut f = fs::OpenOptions::new().write(true).open(partial)?;
        f.seek(SeekFrom::Start(*saved.keys().next().unwrap() * PIECE))?;
        f.write_all(b"corrupted")?;
    }
    c.endpoint.get().unwrap().close().await;
    drop(c);
    let c = node(dir, "c", &lookup).await?;
    let task = c.library.claim()?.unwrap();
    assert_eq!(task.id, id);
    a.limit.store(0, Relaxed);
    b.limit.store(0, Relaxed);
    b.library_action(&id, "seed", false)?;
    assert!(
        b.response(&key(&c), request(hash, bytes.len() as u64, 1))
            .await
            .is_err()
    );
    a.library.served.store(0, Relaxed);
    assert!(c.download(&task).await?);
    assert_eq!(fs::read(c.folder.join("Папка/x.bin"))?, bytes);
    assert_eq!(a.library.served.load(Relaxed), 10 - saved.len() + 1);
    assert!(!c.library.seeds()?[0].2);
    assert_eq!(c.library_items()?[0].status, "done");
    fs::write(root.join("x.bin"), vec![1; bytes.len()])?;
    assert!(
        a.response(&key(&c), request(hash, bytes.len() as u64, 0))
            .await
            .is_err()
    );
    shutdown(&[&a, &b, &c, &outsider]).await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "uses public N0 discovery and relay infrastructure"]
async fn relay_only_catalog_and_file() -> ResultOf {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let mut nodes = vec![];
    for name in ["source", "recipient"] {
        let app = App::new(dir.join(name), dir.join(format!("received-{name}")))?;
        let ep = Endpoint::builder(presets::N0)
            .clear_ip_transports()
            .alpns(vec![DATA.to_vec(), CATALOG.to_vec(), PROTOCOL.to_vec()])
            .bind()
            .await?;
        timeout(Duration::from_secs(30), ep.online()).await?;
        assert_eq!(ep.addr().ip_addrs().count(), 0);
        app.view.lock().unwrap().id = ep.id().to_string();
        app.endpoint.set(ep.clone()).unwrap();
        let server = app.clone();
        tokio::spawn(async move {
            server.listen(ep).await;
        });
        nodes.push(app);
    }
    let a = &nodes[0];
    let b = &nodes[1];
    // Account friends exchange only endpoint IDs, without relay hints.
    a.contact(key(b), Some("b".into()))?;
    b.contact(key(a), Some("a".into()))?;
    assert_eq!(a.probe(&key(b), false).await?.3, "Relay");
    a.view.lock().unwrap().online.insert(key(b), true);
    let personal = dir.join("personal.bin");
    fs::write(&personal, vec![17; 131073])?;
    a.enqueue(&key(b), personal.clone())?;
    let worker = tokio::spawn(a.clone().dispatch());
    timeout(Duration::from_secs(60), async {
        loop {
            let job = b.view.lock().unwrap().active.first().cloned();
            if let Some(j) = job
                && j.status == "ask"
            {
                b.action(j.token, "accept".into());
            }
            if a.pending().is_empty() && b.folder.join("personal.bin").exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await?;
    worker.abort();
    let _ = worker.await;
    assert_eq!(
        fs::read(personal)?,
        fs::read(b.folder.join("personal.bin"))?
    );
    let path = dir.join("sample.bin");
    fs::write(&path, vec![42; PIECE as usize + 123])?;
    a.publish(path.clone(), vec![key(b)])?;
    timeout(Duration::from_secs(40), b.refresh_catalog(&key(a))).await??;
    let item = b.library_items()?.pop().unwrap();
    b.library_action(&item.id, "download", false)?;
    let task = b.library.claim()?.unwrap();
    assert!(timeout(Duration::from_secs(100), b.download(&task)).await??);
    assert_eq!(fs::read(path)?, fs::read(b.folder.join("sample.bin"))?);
    shutdown(&[a, b]).await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parallel_queue_pause_and_resume() -> ResultOf {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let lookup = MemoryLookup::new();
    let a = node(dir, "a", &lookup).await?;
    let b = node(dir, "b", &lookup).await?;
    pair(&a, &b)?;
    let names = ["one.txt", "two.txt", "three.txt"];
    for name in names {
        let path = dir.join(name);
        fs::write(&path, name)?;
        a.publish(path, vec![key(&b)])?;
    }
    b.refresh_catalog(&key(&a)).await?;
    b.refresh_catalog(&key(&a)).await?;
    let items = b.library_items()?;
    assert_eq!(items.len(), 3);
    for item in &items {
        b.library_action(&item.id, "download", true)?;
    }
    b.library_action(&items[1].id, "pause", false)?;
    let worker = tokio::spawn(b.clone().schedule());
    timeout(Duration::from_secs(20), async {
        while b
            .library_items()
            .unwrap()
            .iter()
            .filter(|x| x.status == "done")
            .count()
            != 2
        {
            tokio::time::sleep(Duration::from_millis(40)).await
        }
    })
    .await?;
    assert!(!b.folder.join(&items[1].name).exists());
    b.library_action(&items[1].id, "resume", false)?;
    timeout(Duration::from_secs(20), async {
        while b
            .library_items()
            .unwrap()
            .iter()
            .any(|x| x.status != "done")
        {
            tokio::time::sleep(Duration::from_millis(40)).await
        }
    })
    .await?;
    for name in names {
        assert_eq!(fs::read_to_string(b.folder.join(name))?, name);
    }
    worker.abort();
    let _ = worker.await;
    shutdown(&[&a, &b]).await;
    Ok(())
}

#[cfg(windows)]
#[tokio::test]
#[ignore = "reads 50 GiB of synthetic data and builds a 200 MiB Bao index on NTFS"]
async fn sparse_in_place() -> ResultOf {
    let dir = tempfile::tempdir_in(Path::new(env!("CARGO_MANIFEST_DIR")).join("target"))?;
    let path = dir.path().join("large.bin");
    fs::File::create_new(&path)?;
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32/fsutil.exe");
    assert!(
        std::process::Command::new(system)
            .args(["sparse", "setflag"])
            .arg(&path)
            .status()?
            .success()
    );
    let size = 50 * 1024 * PIECE;
    fs::OpenOptions::new()
        .write(true)
        .open(&path)?
        .set_len(size)?;
    let lookup = MemoryLookup::new();
    let source = node(dir.path(), "a", &lookup).await?;
    let client = node(dir.path(), "b", &lookup).await?;
    pair(&source, &client)?;
    source.publish(path.clone(), vec![key(&client)])?;
    let (offer, root, _) = source.library.seeds()?.last().unwrap().clone();
    assert_eq!(root, path.canonicalize()?);
    let hash = offer.manifest.files[0].hash.unwrap();
    let proof = source
        .library
        .index
        .join(hash.to_string())
        .metadata()?
        .len();
    assert!(proof < size / 200);
    println!("original {size} bytes, index {proof} bytes");
    let conn = client
        .dial(
            client.endpoint.get().unwrap(),
            key(&source).parse::<iroh::EndpointId>()?.into(),
            DATA,
        )
        .await?;
    let bytes = fetch(conn, hash, size, size / PIECE - 1).await?;
    assert_eq!(bytes, vec![0; PIECE as usize]);
    shutdown(&[&source, &client]).await;
    drop(client);
    drop(source);
    dir.close()?;
    Ok(())
}

#[tokio::test]
async fn finalize_after_restart_never_replaces_unrelated_files() -> ResultOf {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let lookup = MemoryLookup::new();
    let a = node(dir, "a", &lookup).await?;
    let b = node(dir, "b", &lookup).await?;
    pair(&a, &b)?;
    let path = dir.join("file.txt");
    fs::write(&path, b"expected")?;
    a.publish(path, vec![key(&b)])?;
    b.refresh_catalog(&key(&a)).await?;
    let id = b.library_items()?.pop().unwrap().id;
    b.library_action(&id, "download", true)?;
    let task = b.library.claim()?.unwrap();
    let dest = b.folder.join("file.txt");
    fs::write(&dest, b"keep me")?;
    assert!(b.download(&task).await.is_err());
    assert_eq!(fs::read(&dest)?, b"keep me");
    b.library
        .db
        .lock()
        .unwrap()
        .execute("INSERT INTO finalizing VALUES(?)", [&id])?;
    assert!(b.download(&task).await.is_err());
    assert_eq!(fs::read(&dest)?, b"keep me");
    fs::write(&dest, b"expected")?;
    shutdown(&[&b]).await;
    drop(b);
    let b = node(dir, "b", &lookup).await?;
    let task = b.library.claim()?.unwrap();
    assert!(b.download(&task).await?);
    assert_eq!(b.library_items()?[0].status, "done");
    assert_eq!(a.library.served.load(Relaxed), 0);
    shutdown(&[&a, &b]).await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn live_source_disconnect_keeps_the_other_source_running() -> ResultOf {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let lookup = MemoryLookup::new();
    let a = node(dir, "a", &lookup).await?;
    let b = node(dir, "b", &lookup).await?;
    let c = node(dir, "c", &lookup).await?;
    pair(&a, &c)?;
    pair(&b, &c)?;
    let path = dir.join("fixture.bin");
    let bytes = vec![0x54; 12 * PIECE as usize + 937];
    fs::write(&path, &bytes)?;
    for src in [&a, &b] {
        src.limit.store(3 * PIECE, Relaxed);
        src.publish(path.clone(), vec![key(&c)])?;
        c.refresh_catalog(&key(src)).await?;
    }
    let id = a.library.seeds()?[0].0.id();
    c.library_action(&id, "download", false)?;
    let task = c.library.claim()?.unwrap();
    let download = tokio::spawn({
        let c = c.clone();
        async move { c.download(&task).await }
    });
    timeout(Duration::from_secs(20), async {
        while a.library.served.load(Relaxed) == 0 || b.library.served.load(Relaxed) == 0 {
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await?;
    assert!(!download.is_finished());
    a.endpoint.get().unwrap().close().await;
    b.limit.store(0, Relaxed);
    assert!(timeout(Duration::from_secs(40), download).await???);
    assert_eq!(fs::read(c.folder.join("fixture.bin"))?, bytes);
    assert!(b.library.served.load(Relaxed) > 6);
    shutdown(&[&a, &b, &c]).await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn offline_personal_queue_restarts_and_resumes_only_approved_content() -> ResultOf {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let lookup = MemoryLookup::new();
    let a = node(dir, "a", &lookup).await?;
    let b = node(dir, "b", &lookup).await?;
    pair(&a, &b)?;
    let path = dir.join("file.bin");
    let bytes = vec![5; 5 * PIECE as usize + 123];
    fs::write(&path, &bytes)?;
    a.enqueue(&key(&b), path.clone())?;
    assert_eq!(a.pending().len(), 1);
    let worker = tokio::spawn(a.clone().dispatch());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(b.view.lock().unwrap().active.is_empty());
    worker.abort();
    let _ = worker.await;
    shutdown(&[&a]).await;
    drop(a);
    let a = node(dir, "a", &lookup).await?;
    assert_eq!(a.pending().len(), 1);
    fs::write(b.dir.join("avatars/0.jpg"), b"damaged")?;
    a.probe(&key(&b), false).await?;
    a.view.lock().unwrap().online.insert(key(&b), true);
    a.limit.store(2 * PIECE, Relaxed);
    let worker = tokio::spawn(a.clone().dispatch());
    timeout(Duration::from_secs(12), async {
        loop {
            let job = b.view.lock().unwrap().active.first().cloned();
            if let Some(j) = job {
                if j.status == "ask" {
                    b.action(j.token, "accept".into())
                }
                if j.done >= PIECE {
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await?;
    worker.abort();
    let _ = worker.await;
    shutdown(&[&a]).await;
    drop(a);
    timeout(Duration::from_secs(10), async {
        while !b.view.lock().unwrap().active.is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await
        }
    })
    .await?;
    let a = node(dir, "a", &lookup).await?;
    assert_eq!(a.pending().len(), 1);
    a.probe(&key(&b), false).await?;
    a.view.lock().unwrap().online.insert(key(&b), true);
    let worker = tokio::spawn(a.clone().dispatch());
    timeout(Duration::from_secs(18), async {
        loop {
            if b.folder.join("file.bin").exists()
                && a.view
                    .lock()
                    .unwrap()
                    .history
                    .first()
                    .is_some_and(|j| j.status == "done")
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await?;
    assert_eq!(fs::read(b.folder.join("file.bin"))?, bytes);
    assert!(b.view.lock().unwrap().history[0].resumed > 0);
    worker.abort();
    let _ = worker.await;
    shutdown(&[&a, &b]).await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn managed_catalog_offline_consent_and_revocation() -> ResultOf {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let lookup = MemoryLookup::new();
    let a = node(dir, "a", &lookup).await?;
    let b = node(dir, "b", &lookup).await?;
    pair(&a, &b)?;
    let root = dir.join("item.bin");
    fs::write(&root, vec![4u8; 123456])?;
    let offer = a.create_offer(root.clone(), vec![], true)?;
    let id = offer.id();
    let snapshot = serde_json::json!({"items":[{"id":id,"author":key(&a),"title":"Title","description":"Example","visibility":"friends","folder":false,"size":123456,"seen":1,"audience":[],"readers":[key(&b)],"sources":[key(&a)]}]});
    for app in [&a, &b] {
        app.library
            .apply_cloud(&snapshot, &serde_json::Value::Null)?;
    }
    assert_eq!(b.library_items()?[0].sources, 0);
    assert!(!b.folder.exists());
    b.library_action(&id, "download", false)?;
    assert!(b.library.claim()?.is_none());
    b.refresh_catalog(&key(&a)).await?;
    let task = b.library.claim()?.unwrap();
    assert!(b.download(&task).await?);
    assert!(!b.library.seeds()?[0].2);
    assert_eq!(fs::read(b.folder.join("item.bin"))?, fs::read(&root)?);
    b.library_action(&id, "seed", true)?;
    assert_eq!(b.library.sync_body()?["seeds"][0], id);
    a.library
        .apply_cloud(&serde_json::json!({"items":[]}), &serde_json::Value::Null)?;
    assert_eq!(a.library.catalog(&key(&b), None)?, b"[]");
    assert!(
        a.response(
            &key(&b),
            request(offer.manifest.files[0].hash.unwrap(), 123456, 0)
        )
        .await
        .is_err()
    );
    fs::remove_file(b.folder.join("item.bin"))?;
    assert_eq!(b.library.sync_body()?["seeds"], serde_json::json!([]));
    a.remove_seed(&id)?;
    assert!(root.exists());
    shutdown(&[&a, &b]).await;
    Ok(())
}
#[test]
fn upgrade_preserves_legacy_profile_and_queue() -> ResultOf {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let db = Db::open(dir.join("library.sqlite3"))?;
    db.execute_batch("CREATE TABLE jobs(id TEXT PRIMARY KEY,body TEXT NOT NULL,folder TEXT NOT NULL,status TEXT NOT NULL,done INTEGER DEFAULT 0,error TEXT DEFAULT '',seed INTEGER NOT NULL,retry INTEGER DEFAULT 0);INSERT INTO jobs(id,body,folder,status,done,seed) VALUES('pending','{}','archive','loading',4096,1);")?;
    drop(db);
    let id = SecretKey::from_bytes(&[19; 32]).public().to_string();
    fs::write(dir.join("identity.key"), [25; 32])?;
    fs::write(
        dir.join("friends.json"),
        serde_json::to_vec(&serde_json::json!({id.clone():"Old friend"}))?,
    )?;
    fs::create_dir(dir.join("chats"))?;
    fs::write(
        dir.join("chats").join(format!("{id}.json")),
        br#"[{"key":42,"mine":true,"time":1,"text":"hello"}]"#,
    )?;
    for _ in 0..2 {
        let app = App::new(dir.into(), dir.join("downloads"))?;
        assert_eq!(app.messages(&id)?[0].text, "hello");
        app.permission(&id, "files".into(), false)?;
        assert!(app.restricted(&id, "files"));
        assert!(!app.restricted(&id, "chat"));
        assert_eq!(app.view.lock().unwrap().contacts[&id], "Old friend");
        assert_eq!(fs::read(dir.join("identity.key"))?, [25; 32]);
        assert_eq!(
            app.library.db.lock().unwrap().query_row(
                "select done from jobs where id='pending' and status='queued' and seed=0",
                [],
                |r| r.get::<_, u64>(0)
            )?,
            4096
        );
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn selection_restart() -> ResultOf {
    let t = tempfile::tempdir()?;
    let dir = t.path();
    let lookup = MemoryLookup::new();
    let a = node(dir, "a", &lookup).await?;
    let b = node(dir, "b", &lookup).await?;
    pair(&a, &b)?;
    let root = dir.join("sub");
    fs::create_dir_all(root.join("inside"))?;
    fs::write(root.join("inside/a.txt"), "chosen")?;
    fs::write(root.join("inside/b.txt"), "other")?;
    a.publish(root, vec![key(&b)])?;
    b.refresh_catalog(&key(&a)).await?;
    let id = b.library_items()?[0].id.clone();
    assert!(b.download_selected(&id, vec![55]).is_err());
    b.download_selected(&id, vec![2])?;
    shutdown(&[&b]).await;
    drop(b);
    let b = node(dir, "b", &lookup).await?;
    let task = b.library.claim()?.unwrap();
    assert!(b.download(&task).await?);
    assert_eq!(fs::read(b.folder.join("sub/inside/a.txt"))?, b"chosen");
    assert!(!b.folder.join("sub/inside/b.txt").exists());
    assert!(b.library.seeds()?.is_empty());
    assert!(b.library_action(&id, "seed", true).is_err());
    let item = &b.library_items()?[0];
    assert!(item.partial && item.done == 6 && item.size == 6);
    shutdown(&[&a, &b]).await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn remote_preview_ranges_and_cancel() -> ResultOf {
    let t = tempfile::tempdir()?;
    let dir = t.path();
    let lookup = MemoryLookup::new();
    let a = node(dir, "a", &lookup).await?;
    let b = node(dir, "b", &lookup).await?;
    pair(&a, &b)?;
    let root = dir.join("media");
    fs::create_dir(&root)?;
    fs::write(root.join("a.html"), "<script>bad()</script>")?;
    fs::write(root.join("b.txt"), vec![65; 90000])?;
    let bytes = (0..PIECE * 5).map(|i| (i % 251) as u8).collect::<Vec<_>>();
    fs::write(root.join("c.mp4"), &bytes)?;
    a.publish(root, vec![key(&b)])?;
    b.refresh_catalog(&key(&a)).await?;
    let id = b.library_items()?[0].id.clone();
    assert!(b.start_preview(&id, 1).is_err());
    let (token, _, _) = b.start_preview(&id, 2)?;
    assert_eq!(b.preview_range(&token, 0, None).await?.2.len(), 65536);
    let (token, _, _) = b.start_preview(&id, 3)?;
    let req = tauri::http::Request::builder()
        .uri(format!("/{token}"))
        .header("Range", "bytes=1200001-1200300")
        .body(vec![])?;
    let response = b.preview_response(req).await;
    assert_eq!(response.status(), 206);
    assert_eq!(response.body(), &bytes[1200001..1200301]);
    assert_eq!(a.library.served.load(Relaxed), 2);
    assert!(!b.folder.exists());
    a.limit.store(32768, Relaxed);
    let run = b.preview_range(&token, 0, None);
    tokio::pin!(run);
    tokio::select! {_=&mut run=>panic!("expected throttled request"),_=tokio::time::sleep(Duration::from_millis(40))=>{}}
    b.stop_preview(&token);
    assert!(timeout(Duration::from_millis(350), run).await?.is_err());
    assert!(b.preview_range(&token, 0, None).await.is_err());
    shutdown(&[&a, &b]).await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn chat_receipts_and_game_install() -> ResultOf {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let lookup = MemoryLookup::new();
    let a = node(dir, "a", &lookup).await?;
    let b = node(dir, "b", &lookup).await?;
    pair(&a, &b)?;
    let ticket = 1 << 41;
    a.chat(key(&b), "Тест".into(), ticket, false).await?;
    assert!(!a.messages(&key(&b))?[0].read);
    b.mark_read(key(&a), vec![ticket + 1]).await?;
    assert!(!a.messages(&key(&b))?[0].read);
    b.mark_read(key(&a), vec![ticket]).await?;
    assert!(a.messages(&key(&b))?[0].read);
    let old: Message = serde_json::from_str(r#"{"key":12,"mine":true,"text":"legacy","time":42}"#)?;
    assert!(!old.read && !old.receipt && !old.unconfirmed);
    let root = dir.join("sample");
    fs::create_dir(&root)?;
    fs::write(root.join("test.exe"), b"inert file")?;
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut game = serde_json::json!({"title":"sample","version":"1.0.0","description":"test","cover":STANDARD.encode(include_bytes!("../../../avatar-test.jpg")),"executable":"../test.exe","platform":std::env::consts::OS});
    assert!(
        a.make_offer(
            root.clone(),
            vec![],
            true,
            Some(serde_json::from_value(game.clone())?)
        )
        .is_err()
    );
    game["executable"] = "test.exe".into();
    let offer = a.make_offer(
        root.clone(),
        vec![],
        true,
        Some(serde_json::from_value(game.clone())?),
    )?;
    let id = offer.id();
    let snapshot = serde_json::json!({"items":[{"id":id,"author":key(&a),"title":"sample","description":"","visibility":"friends","folder":true,"size":10,"seen":1,"audience":[],"readers":[key(&b)],"sources":[key(&a)]}]});
    for app in [&a, &b] {
        app.library
            .apply_cloud(&snapshot, &serde_json::Value::Null)?;
    }
    b.refresh_catalog(&key(&a)).await?;
    assert!(
        b.game_action(&id, "install", Some(b.dir.to_string_lossy().into()), |_| {
            false
        })
        .is_err()
    );
    b.game_action(&id, "install", Some(dir.to_string_lossy().into()), |_| {
        false
    })?;
    let task = b.library.claim()?.unwrap();
    assert!(b.download(&task).await?);
    assert!(b.library_items()?[0].installed);
    game["version"] = "1.1.0".into();
    let next = a.make_offer(root, vec![], true, Some(serde_json::from_value(game)?))?;
    let mut both = snapshot.clone();
    let mut card = both["items"][0].clone();
    card["id"] = next.id().into();
    both["items"].as_array_mut().unwrap().push(card);
    for app in [&a, &b] {
        app.library.apply_cloud(&both, &snapshot)?;
    }
    b.refresh_catalog(&key(&a)).await?;
    assert_eq!(
        b.library_items()?
            .iter()
            .find(|i| i.id == id)
            .unwrap()
            .update,
        Some(next.id())
    );
    b.game_action(
        &next.id(),
        "install",
        Some(dir.to_string_lossy().into()),
        |_| false,
    )?;
    let upgrade = b.library.claim()?.unwrap();
    assert!(b.download(&upgrade).await?);
    assert_ne!(task.folder, upgrade.folder);
    b.game_action(&next.id(), "verify", None, |_| false)?;
    b.game_action(&id, "verify", None, |_| false)?;
    assert!(b.game_action(&id, "launch", None, |_| false).is_err());
    let file = task.folder.join("sample/test.exe");
    fs::write(&file, b"tamper")?;
    assert!(b.game_action(&id, "verify", None, |_| false).is_err());
    assert!(b.game_action(&id, "launch", None, |_| true).is_err());
    fs::write(&file, b"inert file")?;
    let extra = task.folder.join("sample/user.txt");
    fs::write(&extra, b"keep")?;
    b.game_action(&id, "remove", None, |_| true)?;
    assert!(extra.exists() && !file.exists());
    shutdown(&[&a, &b]).await;
    Ok(())
}
