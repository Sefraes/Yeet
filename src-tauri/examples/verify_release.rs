//! Offline Windows release check. No installation, account, profile or network.
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{env, fs, path::PathBuf};
use tauri_plugin_updater::UpdaterExt;

fn main() {
    let root = PathBuf::from(env::args_os().nth(1).expect("release directory"));
    let current = env::args().nth(2).expect("current version");
    let mut ctx = tauri::generate_context!();
    ctx.config_mut().app.windows.clear();
    ctx.config_mut().identifier = "io.github.sefraes.yeet.verify".into();
    ctx.package_info_mut().version = current.parse().unwrap();
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| {
            let updater = app
                .handle()
                .updater_builder()
                .version_comparator(|v, r| {
                    r.version.pre.is_empty() && r.version.cmp_precedence(&v).is_gt()
                })
                .build()?;
            let manifest: serde_json::Value =
                serde_json::from_slice(&fs::read(root.join("latest.json"))?)?;
            let target = manifest["version"].as_str().unwrap();
            let update = updater.restore_update(manifest.clone())?;
            if current == target {
                assert!(update.is_none());
            } else {
                let u = update.expect("expected a newer stable release");
                assert_eq!(u.current_version, current);
                let name = format!("Yeet-{target}-windows-x86_64-setup.exe");
                assert_eq!(
                    u.download_url.as_str(),
                    format!("https://github.com/Sefraes/Yeet/releases/download/v{target}/{name}")
                );
                assert_eq!(
                    u.signature,
                    fs::read_to_string(root.join(format!("{name}.sig")))?.trim()
                );
                let mut data = fs::read(root.join(name))?;
                u.verify(&data)?;
                data[23] ^= 1;
                assert!(u.verify(&data).is_err());
                data[23] ^= 1;
                let mut forged = manifest.clone();
                forged["version"] = serde_json::json!("99.0.0");
                assert!(
                    updater
                        .restore_update(forged)?
                        .unwrap()
                        .verify(&data)
                        .is_err()
                );
            }
            let config: serde_json::Value =
                serde_json::from_str(include_str!("../tauri.conf.json"))?;
            let decode = |s: &str| String::from_utf8(STANDARD.decode(s.trim()).unwrap()).unwrap();
            let pk = minisign_verify::PublicKey::decode(&decode(
                config["plugins"]["updater"]["pubkey"].as_str().unwrap(),
            ))?;
            let sig = minisign_verify::Signature::decode(&decode(&fs::read_to_string(
                root.join("YEET-Installer.exe.sig"),
            )?))?;
            let mut web = fs::read(root.join("YEET-Installer.exe"))?;
            pk.verify(&web, &sig, false)?;
            web[10] ^= 1;
            assert!(pk.verify(&web, &sig, false).is_err());
            println!("PASS {current} -> {target} / signed web installer");
            std::process::exit(0)
        })
        .run(ctx)
        .unwrap();
}
