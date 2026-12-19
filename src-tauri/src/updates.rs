use super::*;
use std::sync::{Mutex, atomic::Ordering};
use tauri::Emitter;
use tauri_plugin_updater::{Update, UpdaterExt};
#[derive(Default)]
pub struct Package(
    Mutex<Option<(Update, Vec<u8>)>>,
    tokio::sync::Mutex<()>,
    Mutex<serde_json::Value>,
);
fn newer(current: &semver::Version, candidate: &semver::Version) -> bool {
    candidate.cmp_precedence(current).is_gt()
}
fn report(h: &tauri::AppHandle, v: serde_json::Value) {
    *h.state::<Package>().2.lock().unwrap() = v.clone();
    let _ = h.emit("yeet-update", v);
}
#[tauri::command]
pub fn update_status(state: tauri::State<'_, Package>) -> serde_json::Value {
    state.2.lock().unwrap().clone()
}
async fn check(h: &tauri::AppHandle) -> Result<(), String> {
    let updater = h
        .updater_builder()
        .version_comparator(|current, release| {
            release.version.pre.is_empty() && newer(&current, &release.version)
        })
        .timeout(std::time::Duration::from_secs(90))
        .build()
        .map_err(|_| "Не удалось настроить обновления.")?;
    let Some(u) = updater
        .check()
        .await
        .map_err(|_| "Сервер недоступен или список обновлений ещё не опубликован.")?
    else {
        report(h, serde_json::json!({"phase":"current"}));
        return Ok(());
    };
    if !u.download_url.as_str().starts_with(&format!(
        "https://github.com/Sefraes/Yeet/releases/download/v{}/Yeet-{}-",
        u.version, u.version
    )) {
        return Err("Адрес обновления отклонён.".into());
    }
    let mut bytes = 0;
    let mut last = 0;
    let status = |phase: &str, done: usize, total: Option<u64>| {
        report(
            h,
            serde_json::json!({"phase":phase,"version":u.version,"notes":u.body,"done":done,"total":total}),
        )
    };
    status("download", 0, None);
    // download verifies the detached signature before returning any bytes.
    let data = u
        .download(
            |size, total| {
                bytes += size;
                if bytes - last >= 512 * 1024 {
                    last = bytes;
                    status("download", bytes, total)
                }
            },
            || {},
        )
        .await
        .map_err(|_| "Не удалось получить или проверить подпись обновления.")?;
    *h.state::<Package>().0.lock().unwrap() = Some((u.clone(), data));
    status("ready", bytes, Some(bytes as u64));
    Ok(())
}
#[tauri::command]
pub async fn check_update(app: tauri::AppHandle) {
    let state = app.state::<Package>();
    let Ok(_check) = state.1.try_lock() else {
        return;
    };
    if state.0.lock().unwrap().is_some() {
        return;
    }
    report(&app, serde_json::json!({"phase":"checking"}));
    if let Err(message) = check(&app).await {
        report(&app, serde_json::json!({"phase":"error","message":message}))
    }
}
pub fn start(h: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(10)).await;
        loop {
            check_update(h.clone()).await;
            tokio::time::sleep(std::time::Duration::from_secs(4 * 3600)).await;
        }
    });
}
#[test]
fn version_order() {
    let v = |s: &str| semver::Version::parse(s).unwrap();
    assert!(semver::Version::parse("0.9.3.1").is_err());
    let build = v("0.9.4-1");
    assert!(newer(&v("0.9.4-0"), &build));
    assert!(newer(&build, &v("0.9.4")));
    assert!(newer(&v("0.9.4-0"), &v("0.9.4")));
    assert!(!newer(&v("0.9.4"), &v("0.9.4")));
    assert!(newer(&v("0.9.9"), &v("0.9.10")));
    assert!(!newer(&build, &build));
    assert!(!newer(&build, &v("0.9.4-1+build")));
    assert!(!newer(&build, &v("0.9.3")));
}
#[tauri::command]
pub async fn install_update(
    app: tauri::AppHandle,
    state: tauri::State<'_, Arc<App>>,
    version: String,
) -> Result<(), String> {
    let p = app.state::<Package>();
    let guard = p.0.lock().unwrap();
    let (u, bytes) = guard
        .as_ref()
        .filter(|(u, _)| {
            u.version == version
                && semver::Version::parse(&version)
                    .is_ok_and(|v| newer(&app.package_info().version, &v))
        })
        .ok_or("Обновление устарело")?;
    if state.installing.swap(true, Ordering::SeqCst) {
        return Err("Установка уже началась".into());
    }
    let result = if state.busy() {
        Err("Дождитесь завершения передач.")
    } else {
        u.install(bytes)
            .map_err(|_| "Не удалось установить обновление.")
    };
    if result.is_ok() {
        app.restart()
    }
    state.installing.store(false, Ordering::SeqCst);
    result.map_err(String::from)
}

#[test]
#[ignore = "run with YEET_TEST_INSTALLER after packaging"]
fn signed_installer_and_tamper_detection() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let config: serde_json::Value =
        serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    let file = std::env::var("YEET_TEST_INSTALLER").unwrap();
    let mut data = std::fs::read(&file).unwrap();
    let decode = |s: &str| String::from_utf8(STANDARD.decode(s.trim()).unwrap()).unwrap();
    let pk = minisign_verify::PublicKey::decode(&decode(
        config["plugins"]["updater"]["pubkey"].as_str().unwrap(),
    ))
    .unwrap();
    let sig = minisign_verify::Signature::decode(&decode(
        &std::fs::read_to_string(format!("{file}.sig")).unwrap(),
    ))
    .unwrap();
    pk.verify(&data, &sig, true).unwrap();
    assert!(
        sig.trusted_comment()
            .split('\t')
            .any(|s| s == concat!("version:", env!("CARGO_PKG_VERSION")))
    );
    data[10] ^= 1;
    assert!(pk.verify(&data, &sig, true).is_err());
}
