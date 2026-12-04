//! Windows'a özgü güvenlik ayarları. Tasarım: `docs/PHASE3_DESIGN.md` Kapı 1.
//!
//! Çalışma alanında `unsafe` yalnızca burada izinlidir ve iki API'yi kapsar:
//! WebView2 ortam seçenekleri ve `WerAddExcludedApplication` (ayrıca hata kutusu). Bağlayıcıların
//! (`webview2-com`, `windows`) bu işlevleri `unsafe` işaretlemesinin nedeni COM ve
//! Win32 çağrılarıdır; aşağıdaki her blok yalnızca sahip olunan değerleri geçirir.
#![allow(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2Controller, ICoreWebView2Environment,
    ICoreWebView2Environment11, ICoreWebView2EnvironmentOptions,
};
use webview2_com::{
    CoreWebView2EnvironmentOptions, CreateCoreWebView2EnvironmentCompletedHandler,
    ProcessFailedEventHandler, take_pwstr, wait_with_pump,
};
use windows::Win32::Foundation::E_POINTER;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::ErrorReporting::WerAddExcludedApplication;
use windows::core::{HSTRING, Interface, PCWSTR, PWSTR};

/// wry'nin varsayılanıyla aynı: mini menü ve SmartScreen kapalı.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection";

/// VaultKey.exe'yi geçerli kullanıcı için Windows Hata Raporlama'dan çıkarır.
/// `false`: çıkarılamadı; arayüz kalıcı uyarı gösterir.
pub fn exclude_from_error_reporting() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let exe = HSTRING::from(exe.as_os_str());
    // SAFETY: `exe`, çağrı boyunca yaşayan, NUL ile biten geçerli bir UTF-16 dizesidir.
    unsafe { WerAddExcludedApplication(&exe, false) }.is_ok()
}

/// Microsoft'a çökme gönderimi kapalı, veri klasörü açık ve özel bir WebView2 ortamı.
/// Pencere oluşturulmadan önce ana iş parçacığında çağrılmalıdır.
/// Hata: HRESULT (mesajda gösterilir; sır içermez).
pub fn create_environment(data_dir: &Path) -> Result<ICoreWebView2Environment, i32> {
    // wry de webview oluştururken aynısını yapar; ortam ondan önce kurulduğu için
    // COM bu iş parçacığında burada başlatılır (tek iş parçacıklı daire, tao ile uyumlu).
    // SAFETY: ayrılmış parametre boş; iş parçacığı ömrü boyunca açık kalması amaçlıdır.
    let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    if initialized.is_err() {
        return Err(initialized.0);
    }
    let data_dir = HSTRING::from(data_dir.as_os_str());
    let options = CoreWebView2EnvironmentOptions::default();
    // SAFETY: ayarlayıcılar yalnızca bu işlevin sahip olduğu seçenek nesnesine yazar.
    unsafe {
        options.set_is_custom_crash_reporting_enabled(true);
        options.set_exclusive_user_data_folder_access(true);
        options.set_are_browser_extensions_enabled(false);
        options.set_additional_browser_arguments(BROWSER_ARGS.to_string());
        options.set_language("tr-TR".to_string());
    }
    let options = ICoreWebView2EnvironmentOptions::from(options);
    let (tx, rx) = mpsc::channel();
    let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
        move |result, environment| {
            let environment = result.and_then(|()| environment.ok_or_else(|| E_POINTER.into()));
            let _ = tx.send(environment);
            Ok(())
        },
    ));
    // SAFETY: tüm bağımsız değişkenler çağrı süresince yaşar; tarayıcı yolu boş
    // (kurulu çalışma zamanı) bırakılır. Tamamlanma bu iş parçacığına gelir ve
    // `wait_with_pump` ile ileti döngüsü döndürülerek beklenir.
    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &data_dir, &options, &handler)
    }
    .map_err(|e| e.code().0)?;
    match wait_with_pump(rx) {
        Ok(result) => result.map_err(|e| e.code().0),
        Err(_) => Err(-1),
    }
}

/// WebView2'nin çökme dökümü klasörü (sabit yazılmaz, ortamdan okunur).
pub fn failure_report_dir(environment: &ICoreWebView2Environment) -> Option<PathBuf> {
    let environment = environment.cast::<ICoreWebView2Environment11>().ok()?;
    let mut raw = PWSTR::null();
    // SAFETY: `raw` çağrının dolduracağı geçerli bir çıktı işaretçisidir; dönen
    // CoTaskMem dizesi `take_pwstr` tarafından kopyalanıp serbest bırakılır.
    unsafe { environment.FailureReportFolderPath(&raw mut raw) }.ok()?;
    let path = take_pwstr(raw);
    (!path.is_empty()).then(|| PathBuf::from(path))
}

/// WebView2 süreci çökünce `on_failure` çağrılır (UI iş parçacığında).
pub fn on_process_failed(
    controller: &ICoreWebView2Controller,
    on_failure: impl Fn() + 'static,
) -> Result<(), ()> {
    let handler = ProcessFailedEventHandler::create(Box::new(move |_, _| {
        on_failure();
        Ok(())
    }));
    let mut token = 0i64;
    // SAFETY: `controller` geçerli bir COM nesnesidir; işleyici WebView2 tarafından
    // sayaçla tutulur; `token` yerel ve çağrı boyunca geçerlidir.
    unsafe {
        let webview = controller.CoreWebView2().map_err(drop)?;
        webview
            .add_ProcessFailed(&handler, &raw mut token)
            .map_err(drop)
    }
}

/// Döküm klasörünün içini siler; klasörün kendisi kalır. En iyi çaba.
pub fn clear_dir(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let _ = match entry.file_type() {
            Ok(kind) if kind.is_dir() => fs::remove_dir_all(&path),
            _ => fs::remove_file(&path),
        };
    }
}

/// Uygulama açılamadığında kullanıcıya gösterilen tek hata kutusu.
pub fn show_fatal(message: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    let text = HSTRING::from(message);
    let title = HSTRING::from("VaultKey");
    // SAFETY: iki dize de çağrı boyunca yaşar; sahip pencere yoktur.
    unsafe {
        MessageBoxW(None, &text, &title, MB_OK | MB_ICONERROR);
    }
}
