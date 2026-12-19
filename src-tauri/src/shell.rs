use std::sync::Mutex;
use tauri::{Emitter, Manager};

pub struct Inbox(pub Mutex<Vec<String>>);

fn selected(args: &[String]) -> Vec<String> {
    if args.get(1).map(String::as_str) != Some("--yeet-send") {
        return vec![];
    }
    args.iter()
        .skip(2)
        .filter(|s| std::path::Path::new(s).is_absolute())
        .take(100)
        .cloned()
        .collect()
}
pub fn initial() -> Inbox {
    Inbox(Mutex::new(selected(
        &std::env::args_os()
            .map(|s| s.to_string_lossy().to_string())
            .collect::<Vec<_>>(),
    )))
}
pub fn forward(handle: &tauri::AppHandle, args: Vec<String>, _: String) {
    if let Some(window) = handle.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
    let paths = selected(&args);
    if paths.is_empty() {
        return;
    }
    handle.state::<Inbox>().0.lock().unwrap().extend(paths);
    let _ = handle.emit("yeet-files", ());
}
#[tauri::command]
pub fn take_files(inbox: tauri::State<Inbox>) -> Vec<String> {
    std::mem::take(&mut *inbox.0.lock().unwrap())
}

#[cfg(windows)]
fn association(enabled: Option<bool>) -> std::io::Result<bool> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    let root = RegKey::predef(HKEY_CURRENT_USER);
    let exe = std::env::current_exe()?;
    let cmd = format!(r#""{}" --yeet-send "%1""#, exe.display());
    let mut installed = true;
    for kind in ["*", "Directory"] {
        let path = format!(r"Software\Classes\{kind}\shell\Yeet.Send");
        let current = root
            .open_subkey(&path)
            .ok()
            .and_then(|k| k.open_subkey("command").ok())
            .and_then(|k| k.get_value::<String, _>("").ok());
        match enabled {
            Some(true) => {
                let (key, _) = root.create_subkey(&path)?;
                key.set_value("", &"Отправить через YEET")?;
                key.set_value("Icon", &format!(r#""{}",0"#, exe.display()))?;
                key.create_subkey("command")?.0.set_value("", &cmd)?;
            }
            Some(false) if current.as_ref() == Some(&cmd) => {
                root.delete_subkey(format!(r"{path}\command"))?;
                root.delete_subkey(&path)?;
            }
            _ => {}
        }
        installed &= current.as_ref() == Some(&cmd);
    }
    Ok(enabled.unwrap_or(installed))
}
#[tauri::command]
pub fn explorer_menu(enabled: Option<bool>) -> Result<bool, String> {
    #[cfg(windows)]
    return association(enabled).map_err(|_| "Не удалось изменить меню Проводника.".into());
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Ok(false)
    }
}
#[test]
fn shell_only_opens_the_picker_for_explicit_absolute_paths() {
    let path = std::env::current_exe().unwrap().display().to_string();
    assert!(selected(&["x".into(), path.clone()]).is_empty());
    assert_eq!(
        selected(&[
            "x".into(),
            "--yeet-send".into(),
            "relative".into(),
            path.clone()
        ]),
        vec![path]
    );
}
