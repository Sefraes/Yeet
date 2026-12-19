mod desktop;
mod shell;
mod transfer;
mod updates;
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
    v.pending = state.pending();
    v.upload_rate = state.upload_rate();
    v.updating_blocked = state.busy();
    v.code = state.code();
    v.lan = state.lan_code();
    v
}

#[tauri::command]
fn permission(
    state: tauri::State<Arc<App>>,
    id: String,
    kind: String,
    allow: bool,
) -> Result<(), String> {
    state
        .permission(&id, kind, allow)
        .map_err(|e| e.to_string())
}
#[tauri::command]
fn contact(state: tauri::State<Arc<App>>, id: String, name: Option<String>) -> Result<(), String> {
    state.contact(id, name)
}

#[tauri::command]
async fn send_file(
    state: tauri::State<'_, Arc<App>>,
    id: String,
    path: String,
) -> Result<(), String> {
    let app = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        app.enqueue(&id, path.into()).map_err(|e| {
            if e.downcast_ref::<std::io::Error>().is_some() {
                "Не удалось прочитать файл.".into()
            } else {
                e.to_string()
            }
        })
    })
    .await
    .map_err(|_| "Не удалось добавить файл.")?
}
#[tauri::command]
fn queue_action(state: tauri::State<Arc<App>>, key: String, action: String) -> Result<(), String> {
    state
        .queue_action(&key, &action)
        .map_err(|_| "Не удалось изменить очередь.".into())
}
#[tauri::command]
async fn account(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Arc<App>>,
    op: String,
    form: Form,
) -> Result<serde_json::Value, String> {
    let result = state.account_op(&op, form).await;
    if result.is_ok()
        && matches!(
            op.as_str(),
            "login" | "discord" | "accept" | "profile" | "verify" | "signup" | "remove" | "block"
        )
    {
        let app = state.inner().clone();
        tauri::async_runtime::spawn(async move {
            let _ = app.drive("sync", serde_json::Value::Null).await;
        });
    }
    if op == "discord" {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
    result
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
fn set_limit(state: tauri::State<Arc<App>>, mb: u64, download: u64) {
    state.download_limit.store(
        download.min(10000) * 1048576,
        std::sync::atomic::Ordering::Relaxed,
    );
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
    if (id == "0" || id.parse::<iroh::EndpointId>().is_ok())
        && state.view.lock().unwrap().pictures.contains_key(&id)
    {
        if let Ok(data) = std::fs::read(state.dir.join("avatars").join(format!("{id}.cloud"))) {
            return Ok(STANDARD.encode(data));
        }
    }
    state
        .photo(&id)
        .map(|d| STANDARD.encode(d))
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn change_avatar(state: tauri::State<'_, Arc<App>>, data: String) -> Result<(), String> {
    state
        .change_photo(STANDARD.decode(data).map_err(|_| "Аватар")?)
        .await
}
#[tauri::command]
fn messages(state: tauri::State<Arc<App>>, id: String) -> Result<Vec<Message>, String> {
    state.conversation(&id).map_err(|e| e.to_string())
}
#[tauri::command]
async fn mark_read(
    state: tauri::State<'_, Arc<App>>,
    id: String,
    keys: Vec<u64>,
) -> Result<(), String> {
    state.mark_read(id, keys).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn chat(
    state: tauri::State<'_, Arc<App>>,
    id: String,
    text: String,
    key: u64,
    retry: bool,
) -> Result<(), String> {
    state
        .chat(id, text, key, retry)
        .await
        .map_err(|_| "Не удалось доставить сообщение. Проверьте, что друг в сети.".to_string())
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

fn start_network(app: Arc<App>) {
    tauri::async_runtime::spawn(async move {
        let mut delay = 2;
        while app.start().await.is_err() {
            app.view.lock().unwrap().error =
                format!("Не удалось запустить сетевой узел. Повтор через {delay} с");
            app.changed.notify_one();
            tokio::time::sleep(std::time::Duration::from_secs(delay)).await;
            delay = (delay * 2).min(60);
        }
    });
}

#[tauri::command]
fn firewall_settings() -> Result<(), String> {
    #[cfg(windows)]
    {
        let root = std::env::var_os("SystemRoot").ok_or("Не найдена папка Windows")?;
        std::process::Command::new(
            std::path::PathBuf::from(root)
                .join("System32")
                .join("control.exe"),
        )
        .args([
            "/name",
            "Microsoft.WindowsFirewall",
            "/page",
            "pageConfigureApps",
        ])
        .spawn()
        .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(not(windows))]
    Err("Только для Windows".into())
}
#[tauri::command]
async fn publish(
    state: tauri::State<'_, Arc<App>>,
    path: String,
    audience: Vec<String>,
    details: Option<serde_json::Value>,
) -> Result<(), String> {
    if let Some(d) = details {
        return state.inner().publish_managed(path.into(), d).await;
    }
    let app = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        app.publish(path.into(), audience)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn start_preview(
    state: tauri::State<'_, Arc<App>>,
    id: String,
    index: usize,
) -> Result<(String, String, u64), String> {
    state.start_preview(&id, index).map_err(|e| e.to_string())
}
#[tauri::command]
fn preview_budget(state: tauri::State<Arc<App>>, token: String, more: bool) -> u64 {
    state.preview_budget(&token, more)
}
#[tauri::command]
fn stop_preview(state: tauri::State<Arc<App>>, token: String) {
    state.stop_preview(&token);
}
#[tauri::command]
async fn read_preview(
    state: tauri::State<'_, Arc<App>>,
    token: String,
    offset: u64,
) -> Result<tauri::ipc::Response, String> {
    state
        .preview_range(&token, offset, None)
        .await
        .map(|(_, _, d)| tauri::ipc::Response::new(d))
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn publication_files(
    state: tauri::State<'_, Arc<App>>,
    id: String,
) -> Result<serde_json::Value, String> {
    state.publication_files(&id).map_err(|e| e.to_string())
}
#[tauri::command]
async fn download_selected(
    state: tauri::State<'_, Arc<App>>,
    id: String,
    indices: Vec<usize>,
) -> Result<(), String> {
    state
        .download_selected(&id, indices)
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn library_items(state: tauri::State<'_, Arc<App>>) -> Result<Vec<Item>, String> {
    let app = state.inner().clone();
    tokio::task::spawn_blocking(move || app.library_items().map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn drive(
    state: tauri::State<'_, Arc<App>>,
    op: String,
    data: serde_json::Value,
) -> Result<serde_json::Value, String> {
    if !matches!(
        op.as_str(),
        "sync" | "edit" | "permission" | "participate" | "delete"
    ) {
        return Err("Неизвестная команда".into());
    }
    state.drive(&op, data).await
}
#[tauri::command]
async fn game_action(
    state: tauri::State<'_, Arc<App>>,
    app: tauri::AppHandle,
    id: String,
    action: String,
    path: Option<String>,
) -> Result<(), String> {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    let core = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        core.game_action(&id, &action, path, |message| {
            app.dialog()
                .message(message)
                .title("YEET · Игры")
                .kind(MessageDialogKind::Warning)
                .buttons(MessageDialogButtons::OkCancel)
                .blocking_show()
        })
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn library_action(
    state: tauri::State<'_, Arc<App>>,
    id: String,
    action: String,
    seed: bool,
) -> Result<(), String> {
    state
        .library_action(&id, &action, seed)
        .map_err(|e| e.to_string())?;
    if action == "seed" && state.view.lock().unwrap().account.signed {
        state.drive("sync", serde_json::Value::Null).await?;
    }
    Ok(())
}
#[tauri::command]
fn tray_preference(state: tauri::State<std::sync::atomic::AtomicBool>, enabled: bool) {
    state.store(enabled, std::sync::atomic::Ordering::Relaxed);
}
fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::{
        menu::{Menu, MenuItem},
        tray::TrayIconBuilder,
    };
    let open = MenuItem::with_id(app, "open", "Открыть Yeet", true, None::<&str>)?;
    let exit = MenuItem::with_id(app, "quit", "Выйти", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &exit])?;
    let mut tray = TrayIconBuilder::new()
        .tooltip("Yeet")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            use tauri::tray::{MouseButton, MouseButtonState, TrayIconEvent};
            match event {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    position,
                    ..
                } => {
                    let app = tray.app_handle().clone();
                    tauri::async_runtime::spawn_blocking(move || {
                        let _ = desktop::mini(&app, position);
                    });
                }
                TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } => desktop::main_window(tray.app_handle().clone()),
                _ => {}
            }
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                }
            }
            "quit" => app.exit(0),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}
pub fn run() {
    tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol("yeetmedia", |ctx, req, responder| {
            let app = ctx.app_handle().state::<Arc<App>>().inner().clone();
            tauri::async_runtime::spawn(async move {
                let response = app.preview_response(req).await;
                responder.respond(response);
            });
        })
        .manage(shell::initial())
        .manage(updates::Package::default())
        .plugin(tauri_plugin_single_instance::init(shell::forward))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .setup(|tauri| {
            let dir = tauri.path().app_local_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let lock = std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(dir.join("instance.lock"))?;
            lock.try_lock()
                .map_err(|_| std::io::Error::other("Профиль Yeet уже открыт"))?;
            tauri.manage(lock);
            let marker = dir.join("profile-version");
            let current = &tauri.package_info().version;
            let saved = if marker.try_exists()? {
                Some(semver::Version::parse(
                    std::fs::read_to_string(&marker)?.trim(),
                )?)
            } else {
                None
            };
            if saved
                .as_ref()
                .is_some_and(|v| v.cmp_precedence(current).is_gt())
            {
                return Err("Профиль создан более новой версией YEET".into());
            }
            if saved.as_ref() != Some(current) {
                let temp = tempfile::NamedTempFile::new_in(&dir)?;
                std::fs::write(temp.path(), current.to_string())?;
                temp.persist(marker)?;
            }
            desktop::register(tauri);
            let tray_ok = setup_tray(tauri).is_ok();
            tauri.manage(std::sync::atomic::AtomicBool::new(false));
            if tray_ok {
                let window = tauri
                    .get_webview_window("main")
                    .ok_or("Missing main window")?;
                let handle = window.clone();
                window.on_window_event(move |event| {
                    if let tauri::WindowEvent::Destroyed = event {
                        if let Some(mini) = handle.app_handle().get_webview_window("mini") {
                            let _ = mini.destroy();
                        }
                    }
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        if handle
                            .state::<std::sync::atomic::AtomicBool>()
                            .load(std::sync::atomic::Ordering::Relaxed)
                            && handle.hide().is_ok()
                        {
                            api.prevent_close();
                        }
                    }
                });
            }
            let state = App::new(dir, tauri.path().download_dir()?.join("Yeet"))
                .map_err(std::io::Error::other)?;
            tauri.manage(
                tempfile::Builder::new()
                    .prefix("yeet-clipboard-")
                    .tempdir()?,
            );
            #[cfg(windows)]
            {
                let window = tauri
                    .get_webview_window("main")
                    .ok_or("Missing main window")?;
                window.with_webview(|webview| {
                    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings3;
                    use windows_core::Interface;
                    // WebView2 must be configured on its owning UI thread.
                    unsafe {
                        if let Ok(settings) = webview
                            .controller()
                            .CoreWebView2()
                            .and_then(|core| core.Settings())
                        {
                            let _ = settings.SetAreDefaultContextMenusEnabled(false);
                            let _ = settings.SetIsZoomControlEnabled(false);
                            let _ = settings.SetAreDevToolsEnabled(false);
                            if let Ok(keys) = settings.cast::<ICoreWebView2Settings3>() {
                                let _ = keys.SetAreBrowserAcceleratorKeysEnabled(false);
                            }
                        }
                    }
                })?;
            }
            let handle = tauri.handle().clone();
            let app = state.clone();
            tauri::async_runtime::spawn(async move {
                use tauri::Emitter;
                loop {
                    app.changed.notified().await;
                    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
                    let _ = handle.emit("yeet-changed", ());
                }
            });
            start_network(state.clone());
            tauri.manage(state);
            updates::start(tauri.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            desktop::current_link,
            desktop::local_media,
            desktop::main_window,
            desktop::received_file,
            drive,
            updates::update_status,
            updates::check_update,
            updates::install_update,
            shell::take_files,
            shell::explorer_menu,
            tray_preference,
            publish,
            start_preview,
            stop_preview,
            read_preview,
            preview_budget,
            publication_files,
            download_selected,
            library_items,
            library_action,
            game_action,
            firewall_settings,
            snapshot,
            set_folder,
            open_downloads,
            avatar,
            change_avatar,
            messages,
            chat,
            mark_read,
            permission,
            contact,
            account,
            queue_action,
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
