#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod session;
mod store;
#[cfg(windows)]
mod win_platform;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tauri::{Emitter, Manager, RunEvent, WebviewWindowBuilder, WindowEvent};

use commands::{AppState, notice_event};
use session::{DEFAULT_IDLE, SystemClock, Vault};
use store::{Store, StoreError};

/// Otomatik kilit uyarısı bu kadar saniye kala gönderilir.
const WARN_SECONDS: u64 = 30;

/// Yalnızca `crash-test` özelliğiyle derlenir: WER dışlamasını elle doğrulamak için
/// süreci bilerek çökertir (PHASE3_DESIGN Kapı 1). Normal sürümde boş işlevlerdir.
mod crash_test {
    #[cfg(feature = "crash-test")]
    const VAR: &str = "VAULTKEY_CRASH_TEST";

    /// `control`: dışlama yapılmaz; yöntemin raporu gördüğünü kanıtlamak için.
    pub fn is_control() -> bool {
        #[cfg(feature = "crash-test")]
        return std::env::var(VAR).is_ok_and(|v| v == "control");
        #[cfg(not(feature = "crash-test"))]
        false
    }

    pub fn schedule() {
        #[cfg(feature = "crash-test")]
        if std::env::var_os(VAR).is_some() {
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_secs(4));
                // Release'te `panic = "abort"`: süreç __fastfail ile sonlanır.
                panic!("crash-test");
            });
        }
    }
}

fn fatal(message: &str) -> ! {
    #[cfg(windows)]
    win_platform::show_fatal(message);
    #[cfg(not(windows))]
    eprintln!("{message}");
    std::process::exit(1);
}

fn main() {
    #[cfg(windows)]
    let error_reporting_excluded =
        !crash_test::is_control() && win_platform::exclude_from_error_reporting();
    #[cfg(not(windows))]
    let error_reporting_excluded = false;

    let report_dir: Arc<std::sync::OnceLock<PathBuf>> = Arc::default();
    let report_dir_setup = Arc::clone(&report_dir);

    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::status,
            commands::create_begin,
            commands::create_cancel,
            commands::unlock,
            commands::unlock_recovery,
            commands::recover_candidate,
            commands::recovery_rekey_begin,
            commands::change_password_begin,
            commands::verify_key,
            commands::lock,
            commands::touch,
        ])
        .setup(move |app| {
            let paths = app.path();
            let vault_dir = paths
                .local_data_dir()
                .map_err(|_| "Yerel uygulama klasörü bulunamadı.")?
                .join("VaultKey");
            let store = match Store::open(&vault_dir) {
                Ok(store) => store,
                Err(StoreError::AlreadyOpen) => fatal("VaultKey zaten açık."),
                Err(e) => fatal(&e.to_string()),
            };
            let handle = app.handle().clone();
            let vault = Arc::new(Vault::new(
                store,
                Arc::new(SystemClock),
                DEFAULT_IDLE,
                Box::new(move |notice| {
                    let (name, payload) = notice_event(notice);
                    let _ = handle.emit_to("main", name, payload);
                }),
            ));
            app.manage(AppState {
                vault: Arc::clone(&vault),
                error_reporting_excluded,
            });

            let config = app
                .config()
                .app
                .windows
                .iter()
                .find(|w| w.label == "main")
                .cloned()
                .ok_or("Pencere yapılandırması yok.")?;
            let builder = WebviewWindowBuilder::from_config(app.handle(), &config)?;

            #[cfg(windows)]
            let builder = {
                let data_dir = paths
                    .app_local_data_dir()
                    .map_err(|_| "Yerel uygulama klasörü bulunamadı.")?;
                // Raporlamalı varsayılan ortama asla düşülmez.
                let environment = match win_platform::create_environment(&data_dir) {
                    Ok(environment) => environment,
                    Err(code) => fatal(&format!(
                        "Güvenli WebView2 ortamı kurulamadı (hata 0x{code:08X}); VaultKey açılmıyor."
                    )),
                };
                if let Some(dir) = win_platform::failure_report_dir(&environment) {
                    win_platform::clear_dir(&dir);
                    let _ = report_dir_setup.set(dir);
                }
                builder.with_environment(environment)
            };

            let window = builder.build()?;
            crash_test::schedule();

            #[cfg(windows)]
            {
                let vault = Arc::clone(&vault);
                let report_dir = Arc::clone(&report_dir_setup);
                window.with_webview(move |webview| {
                    let registered =
                        win_platform::on_process_failed(&webview.controller(), move || {
                            let vault = Arc::clone(&vault);
                            let report_dir = Arc::clone(&report_dir);
                            std::thread::spawn(move || {
                                vault.lock();
                                if let Some(dir) = report_dir.get() {
                                    win_platform::clear_dir(dir);
                                }
                            });
                        });
                    if registered.is_err() {
                        fatal("WebView2 çökme izlemesi kurulamadı; VaultKey açılmıyor.");
                    }
                })?;
            }

            {
                let vault = Arc::clone(&vault);
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    loop {
                        std::thread::sleep(Duration::from_secs(1));
                        if let Some(left) = vault.tick()
                            && left.as_secs() <= WARN_SECONDS
                        {
                            let _ = handle.emit_to("main", "lock-warning", left.as_secs());
                        }
                    }
                });
            }

            {
                let vault = Arc::clone(&vault);
                window.on_window_event(move |event| {
                    if matches!(
                        event,
                        WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed
                    ) {
                        vault.lock();
                    }
                });
            }
            Ok(())
        })
        .build(tauri::generate_context!());

    let app = match app {
        Ok(app) => app,
        Err(_) => fatal("VaultKey başlatılamadı."),
    };
    app.run(move |handle, event| {
        if let RunEvent::Exit = event {
            if let Some(state) = handle.try_state::<AppState>() {
                state.vault.lock();
            }
            #[cfg(windows)]
            if let Some(dir) = report_dir.get() {
                win_platform::clear_dir(dir);
            }
        }
    });
}
