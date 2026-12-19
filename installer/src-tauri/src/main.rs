#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{Emitter, Manager};

const REPO: &str = "https://github.com/Sefraes/Yeet/releases/download";
const NETWORK: &str = "Нет связи с GitHub. Проверьте интернет и повторите.";
const INVALID: &str = "Файл повреждён или подпись не соответствует версии. Запуск запрещён.";
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    published_at: Option<String>,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
}
#[derive(Serialize, Clone)]
struct Build {
    version: String,
    preview: bool,
    date: String,
    size: u64,
    #[serde(skip)]
    url: String,
}
#[derive(Default)]
struct State {
    builds: Mutex<Vec<Build>>,
    cancel: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
}
fn platform() -> Result<&'static str, String> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Ok("windows-x86_64"),
        ("macos", "aarch64") => Err("Установка на Apple Silicon пока недоступна".into()),
        _ => Err("Поддерживается Windows x64".into()),
    }
}
fn catalog(releases: Vec<Release>, target: &str) -> Vec<Build> {
    let mut list = vec![];
    for r in releases {
        if r.draft {
            continue;
        }
        let Some(date) = r.published_at else { continue };
        let version = r.tag_name.strip_prefix('v').unwrap_or(&r.tag_name);
        let Ok(v) = semver::Version::parse(version) else {
            continue;
        };
        if !v.build.is_empty() {
            continue;
        }
        let names = [
            format!("Yeet-{version}-{target}-setup.exe"),
            format!("Yeet-{version}-Windows-x64-setup.exe"),
            format!("Yeet_{version}_x64-setup.exe"),
        ];
        if let Some(a) = r.assets.iter().find(|a| {
            names.contains(&a.name)
                && (1..=268435456).contains(&a.size)
                && r.assets
                    .iter()
                    .any(|s| s.name == format!("{}.sig", a.name) && (1..=8192).contains(&s.size))
        }) {
            list.push((
                v.clone(),
                Build {
                    version: version.into(),
                    preview: r.prerelease || !v.pre.is_empty(),
                    date,
                    size: a.size,
                    url: format!("{REPO}/{}/{}", r.tag_name, a.name),
                },
            ));
        }
    }
    list.sort_by(|a, b| b.0.cmp(&a.0));
    list.dedup_by(|a, b| a.0 == b.0);
    list.into_iter().map(|(_, b)| b).collect()
}
#[cfg(windows)]
fn installed() -> Option<String> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    let k = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Yeet")
        .ok()?;
    let path: String = k.get_value("InstallLocation").ok()?;
    PathBuf::from(path.trim_matches('"'))
        .join("yeet.exe")
        .is_file()
        .then(|| k.get_value("DisplayVersion").ok())
        .flatten()
}
#[cfg(not(windows))]
fn installed() -> Option<String> {
    None
}

fn compatible(version: &str, current: Option<&str>, profile: bool) -> Result<(), String> {
    let requested = semver::Version::parse(version).map_err(|_| INVALID)?;
    if let Some(current) = current {
        let current = semver::Version::parse(current)
            .map_err(|_| "Неизвестный формат установленной версии. Откат заблокирован.")?;
        if requested < current {
            return Err(
                "Совместимость данных со старой версией не подтверждена. Откат заблокирован."
                    .into(),
            );
        }
    } else if profile && requested < semver::Version::new(0, 9, 4) {
        return Err("Найден профиль YEET. Установка старой версии заблокирована.".into());
    }
    Ok(())
}
fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("YEET-Installer/1")
        .https_only(true)
        .timeout(Duration::from_secs(300))
        .connect_timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| NETWORK.into())
}
#[tauri::command]
fn local_version() -> Option<String> {
    installed()
}
#[tauri::command]
async fn releases(state: tauri::State<'_, State>) -> Result<Vec<Build>, String> {
    let target = platform()?;
    let client = client()?;
    let mut rows = vec![];
    for page in 1.. {
        let response = client
            .get(format!(
                "https://api.github.com/repos/Sefraes/Yeet/releases?per_page=100&page={page}"
            ))
            .timeout(Duration::from_secs(25))
            .send()
            .await
            .map_err(|_| NETWORK)?;
        match response.status().as_u16() {
            404 => return Err("Публичные релизы YEET пока недоступны.".into()),
            403 | 429 => return Err("GitHub ограничил запросы. Попробуйте позже.".into()),
            200 => (),
            _ => return Err(NETWORK.into()),
        }
        let batch: Vec<Release> = response
            .json()
            .await
            .map_err(|_| "Некорректный список версий.")?;
        let last = batch.len() < 100;
        rows.extend(batch);
        if last {
            break;
        }
    }
    let builds = catalog(rows, target);
    *state.builds.lock().unwrap() = builds.clone();
    Ok(builds)
}
fn verify(data: &[u8], sig: &[u8], version: &str) -> Result<(), String> {
    let decode = |s: &str| {
        String::from_utf8(STANDARD.decode(s.trim()).map_err(|_| INVALID)?).map_err(|_| INVALID)
    };
    let config: serde_json::Value =
        serde_json::from_str(include_str!("../../../src-tauri/tauri.conf.json")).unwrap();
    let key = minisign_verify::PublicKey::decode(&decode(
        config["plugins"]["updater"]["pubkey"].as_str().unwrap(),
    )?)
    .map_err(|_| INVALID)?;
    let signature = minisign_verify::Signature::decode(&decode(
        std::str::from_utf8(sig).map_err(|_| INVALID)?,
    )?)
    .map_err(|_| INVALID)?;
    key.verify(data, &signature, false).map_err(|_| INVALID)?;
    let comment = signature.trusted_comment();
    if !comment
        .split('\t')
        .any(|s| s == format!("version:{version}"))
        || !comment
            .split('\t')
            .any(|s| s == format!("file:Yeet_{version}_x64-setup.exe"))
    {
        return Err(INVALID.into());
    }
    Ok(())
}
async fn fetch(
    client: &reqwest::Client,
    url: &str,
    limit: u64,
    window: Option<&tauri::Window>,
) -> Result<Vec<u8>, String> {
    let mut r = client
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|_| NETWORK)?;
    let mut data = vec![];
    let start = Instant::now();
    let mut last = 0;
    while let Some(c) = r.chunk().await.map_err(|_| NETWORK)? {
        if (data.len() + c.len()) as u64 > limit {
            return Err(INVALID.into());
        }
        data.extend_from_slice(&c);
        if let Some(w) = window {
            let ms = start.elapsed().as_millis() as u64;
            if ms >= last + 125 || data.len() as u64 == limit {
                last = ms;
                let _ = w.emit(
                    "progress",
                    (data.len(), data.len() as u64 * 1000 / ms.max(1)),
                );
            }
        }
    }
    Ok(data)
}
#[tauri::command]
fn cancel(state: tauri::State<State>) {
    if let Some(tx) = state.cancel.lock().unwrap().take() {
        let _ = tx.send(());
    }
}
fn check_profile(window: &tauri::Window, b: &Build) -> Result<(), String> {
    let profile = window
        .path()
        .local_data_dir()
        .map_err(|_| "Профиль недоступен")?
        .join("io.github.sefraes.yeet");
    compatible(
        &b.version,
        installed().as_deref(),
        profile.join("identity.key").exists(),
    )?;
    let marker = profile.join("profile-version");
    if marker
        .try_exists()
        .map_err(|_| "Не удалось проверить версию профиля")?
    {
        let saved =
            std::fs::read_to_string(marker).map_err(|_| "Не удалось прочитать версию профиля")?;
        compatible(&b.version, Some(saved.trim()), true)?;
    }
    if profile.join("instance.lock").exists() {
        let f = std::fs::OpenOptions::new()
            .write(true)
            .open(profile.join("instance.lock"))
            .map_err(|_| "Профиль занят")?;
        f.try_lock()
            .map_err(|_| "Завершите передачи и выйдите из YEET через трей.")?;
    }
    Ok(())
}
#[tauri::command]
async fn install(
    window: tauri::Window,
    state: tauri::State<'_, State>,
    version: String,
) -> Result<String, String> {
    let b = state
        .builds
        .lock()
        .unwrap()
        .iter()
        .find(|b| b.version == version)
        .cloned()
        .ok_or(INVALID)?;
    check_profile(&window, &b)?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    {
        let mut slot = state.cancel.lock().unwrap();
        if slot.is_some() {
            return Err("Загрузка уже начата".into());
        }
        *slot = Some(tx);
    }
    let result = tokio::select! {
        biased;
        _=rx=>Err("Загрузка отменена".to_string()),
        res=async{
            let c=client()?;
            let sig=fetch(&c,&format!("{}.sig",b.url),8192,None).await?;
            let data=fetch(&c,&b.url,b.size,Some(&window)).await?;
            if data.len() as u64!=b.size{return Err(INVALID.to_string())}
            verify(&data,&sig,&b.version)?;
            Ok(data)
        }=>res
    };
    let active = state.cancel.lock().unwrap().take();
    let data = result?;
    if active.is_none() {
        return Err("Загрузка отменена".into());
    }
    check_profile(&window, &b)?;
    let dir = tempfile::tempdir().map_err(|_| "Нет места для установки")?;
    let path = dir.path().join("Yeet-setup.exe");
    std::fs::write(&path, data).map_err(|_| "Ошибка записи установщика")?;
    let _ = window.emit("wizard", ());
    let exit = tauri::async_runtime::spawn_blocking(move || {
        let _dir = dir;
        std::process::Command::new(path).status()
    })
    .await
    .map_err(|_| INVALID)?
    .map_err(|_| "Не удалось открыть мастер установки")?;
    if !exit.success() || installed().as_ref() != Some(&version) {
        return Err("Установка не завершена.".into());
    }
    Ok(version)
}
fn main() {
    tauri::Builder::default()
        .manage(State::default())
        .invoke_handler(tauri::generate_handler![
            local_version,
            releases,
            install,
            cancel
        ])
        .run(tauri::generate_context!())
        .expect("YEET Installer");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn channels() {
        let mut rows = vec![];
        for v in ["0.9.4-1", "0.9.4", "0.9.10", "0.9.5", "bad"] {
            let name = format!("Yeet-{v}-windows-x86_64-setup.exe");
            let mut assets = vec![Asset {
                name: name.clone(),
                size: 123,
            }];
            if v != "0.9.5" {
                assets.push(Asset {
                    name: format!("{name}.sig"),
                    size: 555,
                })
            }
            rows.push(Release {
                tag_name: format!("v{v}"),
                draft: false,
                prerelease: false,
                published_at: Some("2026".into()),
                assets,
            })
        }
        let c = catalog(rows, "windows-x86_64");
        assert_eq!(c.len(), 3);
        assert_eq!(c[0].version, "0.9.10");
        assert!(c[2].preview);
        assert!(compatible("0.9.4", Some("0.9.4-1"), true).is_ok());
        assert!(compatible("0.9.4-1", Some("0.9.4"), true).is_err());
    }
    #[test]
    #[ignore]
    fn signature() {
        let file = std::env::var("YEET_TEST_INSTALLER").unwrap();
        let version = std::env::var("YEET_TEST_VERSION").unwrap();
        let sig = std::fs::read(format!("{file}.sig")).unwrap();
        let mut data = std::fs::read(file).unwrap();
        verify(&data, &sig, &version).unwrap();
        assert!(verify(&data, &sig, "99.1.1").is_err());
        data[22] ^= 1;
        assert!(verify(&data, &sig, &version).is_err());
        assert!(verify(&data, &[], &version).is_err());
    }
}
