use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::fs;
use tauri::{Emitter, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_deep_link::DeepLinkExt;
#[tauri::command]
pub fn current_link(app: tauri::AppHandle) -> Option<String> {
    app.deep_link()
        .get_current()
        .ok()
        .flatten()?
        .first()
        .map(ToString::to_string)
}
pub fn register(app: &tauri::App) {
    let h = app.handle().clone();
    app.deep_link().on_open_url(move |event| {
        if let Some(url) = event.urls().first() {
            main_window(h.clone());
            let _ = h.emit_to("main", "yeet-link", url.as_str());
        }
    });
}
#[tauri::command]
pub fn main_window(app: tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("mini") {
        let _ = w.hide();
    }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}
pub fn mini(app: &tauri::AppHandle, pos: tauri::PhysicalPosition<f64>) -> tauri::Result<()> {
    let w = if let Some(w) = app.get_webview_window("mini") {
        if w.is_visible()? {
            return w.hide();
        }
        w
    } else {
        let w = WebviewWindowBuilder::new(app, "mini", WebviewUrl::App("index.html".into()))
            .inner_size(356., 420.)
            .decorations(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .visible(false)
            .build()?;
        let c = w.clone();
        w.on_window_event(move |event| {
            if let tauri::WindowEvent::Focused(false) = event {
                let _ = c.hide();
            }
        });
        w
    };
    if let Some(m) = app.monitor_from_point(pos.x, pos.y)? {
        let area = m.work_area();
        let size = w.outer_size()?;
        let x = area.position.x;
        let y = area.position.y;
        let right = x + area.size.width as i32 - size.width as i32;
        let bottom = y + area.size.height as i32 - size.height as i32;
        let top = if pos.y as i32 > y + area.size.height as i32 / 2 {
            pos.y as i32 - size.height as i32 - 8
        } else {
            pos.y as i32 + 8
        };
        w.set_position(tauri::PhysicalPosition::new(
            (pos.x as i32 - size.width as i32 / 2).clamp(x, right.max(x)),
            top.clamp(y, bottom.max(y)),
        ))?;
    }
    w.show()?;
    w.set_focus()
}
#[tauri::command]
pub fn local_media(
    state: tauri::State<Arc<App>>,
    key: String,
    value: Option<String>,
) -> Result<String, String> {
    if !matches!(
        key.as_str(),
        "background"
            | "message"
            | "incoming"
            | "download"
            | "received"
            | "sent"
            | "error"
            | "request"
            | "update"
    ) {
        return Err("Нет события".into());
    }
    let dir = state.dir.join("media");
    fs::create_dir_all(&dir).map_err(|_| "Нет доступа к папке")?;
    let path = dir.join(&key);
    if let Some(value) = value {
        if value.is_empty() {
            if path.exists() {
                fs::remove_file(path).map_err(|_| "Не удалось удалить")?
            }
            return Ok(String::new());
        }
        let (kind, payload) = value.split_once(',').ok_or("Неверный формат")?;
        if value.len() > 24 * 1024 * 1024
            || !(if key == "background" {
                matches!(
                    kind,
                    "data:image/jpeg;base64" | "data:image/png;base64" | "data:image/webp;base64"
                )
            } else {
                matches!(
                    kind,
                    "data:audio/mpeg;base64" | "data:audio/wav;base64" | "data:audio/ogg;base64"
                )
            })
        {
            return Err("Проверьте размер и формат".into());
        }
        let bytes = STANDARD.decode(payload).map_err(|_| "Неверные данные")?;
        let tmp = tempfile::NamedTempFile::new_in(&dir).map_err(|_| "Не удалось сохранить")?;
        use std::io::Write;
        writeln!(tmp.as_file(), "{kind}")
            .and_then(|_| tmp.as_file().write_all(&bytes))
            .map_err(|_| "Не удалось записать")?;
        tmp.persist(&path).map_err(|_| "Не удалось сохранить")?;
        return Ok(String::new());
    }
    if !path.exists() {
        return Ok(String::new());
    }
    let bytes = fs::read(path).map_err(|_| "Ошибка чтения")?;
    let i = bytes.iter().position(|b| *b == 10).ok_or("Ошибка файла")?;
    Ok(format!(
        "{},{}",
        String::from_utf8_lossy(&bytes[..i]),
        STANDARD.encode(&bytes[i + 1..])
    ))
}
#[tauri::command]
pub fn received_file(
    state: tauri::State<Arc<App>>,
    token: u64,
    mode: String,
) -> Result<String, String> {
    let path = state.received(token).ok_or("Файл перемещён или удалён")?;
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    let mime = match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "txt" | "md" | "log" => "text/plain",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        _ => "",
    };
    if mode == "check" {
        return Ok(String::new());
    }
    if mode == "preview" {
        if mime.is_empty() || path.metadata().map_err(|_| "Ошибка файла")?.len() > 8388608
        {
            return Err("Предпросмотр недоступен для этого файла".into());
        }
        let bytes = fs::read(&path).map_err(|_| "Не удалось прочитать файл")?;
        return Ok(format!("data:{mime};base64,{}", STANDARD.encode(bytes)));
    }
    let target = if mode == "open" && !mime.is_empty() {
        path.as_path()
    } else {
        path.parent().ok_or("Нет папки")?
    };
    #[cfg(windows)]
    let result = std::process::Command::new("explorer.exe")
        .arg(target)
        .spawn();
    #[cfg(not(windows))]
    let result = std::process::Command::new("open").arg(target).spawn();
    result.map_err(|_| "Не удалось открыть")?;
    Ok(String::new())
}
