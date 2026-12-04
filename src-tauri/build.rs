fn main() {
    // Uygulama komutları izin listesine alınır: listede olmayan komut çağrılamaz.
    // Liste `src/commands.rs` içindeki `COMMANDS` ve `capabilities/main.json` ile aynıdır.
    const COMMANDS: &[&str] = &[
        "status",
        "create_begin",
        "create_cancel",
        "unlock",
        "unlock_recovery",
        "recover_candidate",
        "recovery_rekey_begin",
        "change_password_begin",
        "verify_key",
        "lock",
        "touch",
    ];
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS));
    if let Err(error) = tauri_build::try_build(attributes) {
        panic!("tauri-build: {error:#}");
    }
}
