mod transfer;
use std::sync::Arc;
use tauri::Manager;
use transfer::*;

#[tauri::command]
async fn set_folder(state: tauri::State<'_, Arc<App>>, path: Option<String>) -> Result<(), String> {
    let app = state.inner().clone();
    tokio::task::spawn_blocking(move || app.set_folder(path.map(Into::into)))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
fn snapshot(state: tauri::State<Arc<App>>) -> View {
    let mut v = state.view.lock().unwrap().clone();
    v.code = state.code();
    v.lan = state.lan_code();
    v
}

#[tauri::command]
fn contact(state: tauri::State<Arc<App>>, id: String, name: Option<String>) -> Result<(), String> {
    state.contact(id, name)
}

#[tauri::command]
fn send_file(state: tauri::State<Arc<App>>, id: String, path: String) -> Result<(), String> {
    let ep = state.endpoint.get().ok_or("Сеть ещё не готова")?.clone();
    let peer = id.parse::<iroh::EndpointId>().map_err(|_| "Неверный ID")?;
    let app = state.inner().clone();
    let path = std::path::PathBuf::from(path);
    let normalized = path.canonicalize().map_err(|_| "Путь недоступен")?;
    let private = app
        .dir
        .canonicalize()
        .map_err(|_| "Каталог профиля недоступен")?;
    if normalized.starts_with(&private) || private.starts_with(&normalized) {
        return Err("Папка содержит данные профиля Yeet".into());
    }
    let meta = path.metadata().map_err(|_| "Файл недоступен")?;
    let mut file = path
        .file_name()
        .ok_or("Выберите подпапку")?
        .to_string_lossy()
        .to_string();
    let folder = meta.is_dir();
    if folder {
        file.push_str(".zip")
    } else if !meta.is_file() {
        return Err("Недоступный файл".into());
    }
    app.begin(&id, file, meta.len(), false)?;
    tauri::async_runtime::spawn(async move {
        let result = app
            .control(async {
                if folder {
                    app.update(|j| j.status = "packing".into());
                    let archive = tokio::task::spawn_blocking(move || pack(path)).await??;
                    app.update(|j| {
                        j.size = archive
                            .as_file()
                            .metadata()
                            .map(|m| m.len())
                            .unwrap_or_default();
                        j.status = "connect".into()
                    });
                    app.send(ep, peer.into(), archive.path().into()).await
                } else {
                    app.send(ep, peer.into(), path).await
                }
            })
            .await;
        app.end(result);
    });
    Ok(())
}
#[tauri::command]
fn action(state: tauri::State<Arc<App>>, token: u64, cmd: String) {
    state.action(token, cmd)
}

fn pack(root: std::path::PathBuf) -> std::io::Result<tempfile::NamedTempFile> {
    use std::io::{self, Write};
    use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};
    let mut temp = tempfile::Builder::new().prefix("yeet-").tempfile()?;
    let skip = temp.path().to_owned();
    let mut zip = ZipWriter::new(temp.as_file_mut());
    let mut dirs = vec![root.clone()];
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    while let Some(dir) = dirs.pop() {
        let mut entries = std::fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()?;
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let path = entry.path();
            let meta = path.symlink_metadata()?;
            #[cfg(windows)]
            if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
                continue;
            }
            if meta.is_symlink() || path == skip {
                continue;
            }
            let name = path
                .strip_prefix(&root)
                .unwrap()
                .to_str()
                .ok_or(io::Error::other("Неверное имя"))?
                .replace('\\', "/");
            if meta.is_dir() {
                zip.add_directory(name, opts)?;
                dirs.push(path)
            } else if meta.is_file() {
                zip.start_file(name, opts.large_file(meta.len() >= u32::MAX as u64))?;
                io::copy(&mut std::fs::File::open(path)?, &mut zip)?;
            }
        }
    }
    zip.finish()?.flush()?;
    Ok(temp)
}
#[tauri::command]
async fn speed_test(
    state: tauri::State<'_, Arc<App>>,
    id: String,
) -> Result<(f64, f64, f64, String), String> {
    state
        .probe(&id, true)
        .await
        .map_err(|_| "Друг недоступен или соединение прервано".into())
}
#[tauri::command]
fn set_limit(state: tauri::State<Arc<App>>, mb: u64) {
    state.limit.store(
        mb.min(10000) * 1048576,
        std::sync::atomic::Ordering::Relaxed,
    );
}
#[tauri::command]
fn clipboard_file(
    cache: tauri::State<'_, tempfile::TempDir>,
    png: bool,
    bytes: Vec<u8>,
) -> Result<String, String> {
    if bytes.len() > 16 * 1024 * 1024 {
        return Err("Максимум 16 МБ".into());
    }
    let dir = cache.path();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!(
        "Clipboard-{:016x}.{}",
        rand::random::<u64>(),
        if png { "png" } else { "txt" }
    ));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

use base64::{Engine, engine::general_purpose::STANDARD};
#[tauri::command]
fn avatar(state: tauri::State<Arc<App>>, id: String) -> Result<String, String> {
    state
        .photo(&id)
        .map(|d| STANDARD.encode(d))
        .map_err(|e| e.to_string())
}
#[tauri::command]
fn change_avatar(state: tauri::State<Arc<App>>, data: String) -> Result<(), String> {
    state
        .picture("0", &STANDARD.decode(data).map_err(|_| "JPEG")?)
        .map_err(|e| e.to_string())
}
#[tauri::command]
fn messages(state: tauri::State<Arc<App>>, id: String) -> Result<Vec<Message>, String> {
    state.messages(&id).map_err(|e| e.to_string())
}
#[tauri::command]
async fn chat(state: tauri::State<'_, Arc<App>>, id: String, text: String) -> Result<(), String> {
    state
        .chat(id, text)
        .await
        .map_err(|e| format!("Доставка не подтверждена. {e}"))
}
#[tauri::command]
fn open_downloads(state: tauri::State<Arc<App>>) -> Result<(), String> {
    let path = std::path::PathBuf::from(&state.view.lock().unwrap().folder);
    if !path.is_absolute() {
        return Err("Проверьте путь в настройках".into());
    }
    std::fs::create_dir_all(&path).map_err(|_| "Папка недоступна")?;
    #[cfg(windows)]
    let program = "explorer.exe";
    #[cfg(target_os = "macos")]
    let program = "/usr/bin/open";
    #[cfg(not(any(windows, target_os = "macos")))]
    let program = "xdg-open";
    std::process::Command::new(program)
        .arg(path)
        .spawn()
        .map_err(|_| "Не удалось открыть папку")?;
    Ok(())
}
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|tauri| {
            let dir = tauri.path().app_local_data_dir()?;
            let state = App::new(dir, tauri.path().download_dir()?.join("Yeet"))
                .map_err(std::io::Error::other)?;
            tauri.manage(
                tempfile::Builder::new()
                    .prefix("yeet-clipboard-")
                    .tempdir()?,
            );
            tauri.manage(state.clone());
            tauri::async_runtime::spawn(async move {
                if let Err(e) = state.start().await {
                    state.view.lock().unwrap().error = e.to_string()
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            set_folder,
            open_downloads,
            avatar,
            change_avatar,
            messages,
            chat,
            contact,
            send_file,
            action,
            speed_test,
            set_limit,
            clipboard_file
        ])
        .run(tauri::generate_context!())
        .expect("Yeet");
}
#[test]
fn archive_tree() -> std::io::Result<()> {
    let dir = tempfile::tempdir()?;
    std::fs::create_dir(dir.path().join("empty"))?;
    std::fs::create_dir(dir.path().join("папка"))?;
    std::fs::write(dir.path().join("папка/test.txt"), b"example")?;
    let file = pack(dir.path().into())?;
    let mut z = zip::ZipArchive::new(file.reopen()?)?;
    assert!(z.by_name("empty/")?.is_dir());
    assert_eq!(
        std::io::read_to_string(z.by_name("папка/test.txt")?)?,
        "example"
    );
    Ok(())
}
