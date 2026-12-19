fn main() {
    println!("cargo:rerun-if-env-changed=YEET_SUPABASE_REF");
    println!("cargo:rerun-if-env-changed=YEET_SUPABASE_KEY");
    println!("cargo:rerun-if-changed=yeet-cloud.json");
    let config = match (
        std::env::var("YEET_SUPABASE_REF"),
        std::env::var("YEET_SUPABASE_KEY"),
    ) {
        (Ok(id), Ok(key)) => Some((id, key)),
        (Err(_), Err(_)) => std::fs::read("yeet-cloud.json").ok().map(|bytes| {
            let v: serde_json::Value =
                serde_json::from_slice(&bytes).expect("Invalid public configuration");
            (
                v["project"].as_str().unwrap().to_string(),
                v["publishable"].as_str().unwrap().to_string(),
            )
        }),
        _ => panic!("Set both YEET_SUPABASE_REF and YEET_SUPABASE_KEY"),
    };
    if let Some((id, key)) = config {
        assert!(
            id.len() == 20
                && id
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
                && key.starts_with("sb_publishable_")
                && key
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c)),
            "Expected Supabase project ref and publishable key only"
        );
        println!("cargo:rustc-env=YEET_SUPABASE_REF={id}");
        println!("cargo:rustc-env=YEET_SUPABASE_KEY={key}");
    }
    tauri_build::build()
}
