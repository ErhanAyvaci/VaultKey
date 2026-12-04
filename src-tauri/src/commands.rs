//! Arayüzün çağırabildiği komutlar. Her girdi burada ve `session` içinde doğrulanır.
//! Tablo: `docs/PHASE3_DESIGN.md` "Tauri komutları". Kayıt içerikleri döndürülmez.
//!
//! Bilinen sınır: parola ve anahtarın IPC JSON tamponları (WebView ve Tauri
//! tarafında) güvenilir biçimde silinemez; Rust tarafına gelen kopya `Zeroizing`'dir.

use std::sync::Arc;

use serde::{Serialize, Serializer};
use tauri::State;
use zeroize::Zeroizing;

use crate::session::{
    KeyFlow, KeyOutcome, MAX_INPUT, Notice, Secret, SessionError, ShownKey, Status, Vault,
};
use crate::store::{Candidate, CandidateKind};

pub struct AppState {
    pub vault: Arc<Vault>,
    /// `WerAddExcludedApplication` başarılı oldu mu.
    pub error_reporting_excluded: bool,
}

pub struct CommandError(SessionError);

impl From<SessionError> for CommandError {
    fn from(e: SessionError) -> Self {
        Self(e)
    }
}

impl Serialize for CommandError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Out {
            code: &'static str,
            message: String,
        }
        let code = match self.0 {
            SessionError::Locked => "locked",
            SessionError::Busy => "busy",
            SessionError::WrongState => "wrong_state",
            SessionError::NoVault => "no_vault",
            SessionError::VaultExists => "vault_exists",
            SessionError::NeedsRecovery => "needs_recovery",
            SessionError::WrongGroups => "wrong_groups",
            SessionError::InputTooLong => "input_too_long",
            SessionError::Core(vaultkey_core::Error::WrongKeyOrCorrupt) => "wrong_key",
            SessionError::Core(_) => "core",
            SessionError::Store(_) => "store",
        };
        Out {
            code,
            message: self.0.to_string(),
        }
        .serialize(serializer)
    }
}

type Reply<T> = Result<T, CommandError>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusOut {
    kind: &'static str,
    candidates: Vec<CandidateOut>,
    info: Option<InfoOut>,
    error_reporting_excluded: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CandidateOut {
    kind: &'static str,
    revision: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct InfoOut {
    revision: u64,
    saved_at: u64,
    has_recovery: bool,
    newer_copy: bool,
}

/// Bir kez gösterilecek kurtarma anahtarı. `groups` 0'dan sayılır.
#[derive(Serialize)]
pub struct KeyOut {
    key: Zeroizing<String>,
    groups: [usize; 3],
}

impl From<ShownKey> for KeyOut {
    fn from(shown: ShownKey) -> Self {
        Self {
            key: shown.display,
            groups: shown.groups,
        }
    }
}

fn candidate_kind(kind: CandidateKind) -> &'static str {
    match kind {
        CandidateKind::Tmp => "tmp",
        CandidateKind::Prev => "prev",
    }
}

/// Komutu ana iş parçacığı dışında çalıştırır. Tauri'de `async` olmayan komutlar
/// ana iş parçacığında yürür; Argon2 ve dosya yazması pencereyi dondurur ve
/// "Kilitle" komutunu sıraya sokar (kod incelemesi, bulgu 1).
async fn off_main<T: Send + 'static>(
    state: &AppState,
    work: impl FnOnce(&Vault) -> Result<T, SessionError> + Send + 'static,
) -> Reply<T> {
    let vault = Arc::clone(&state.vault);
    match tauri::async_runtime::spawn_blocking(move || work(&vault)).await {
        Ok(result) => Ok(result?),
        Err(_) => Err(SessionError::Core(vaultkey_core::Error::Internal).into()),
    }
}

#[tauri::command]
pub async fn status(state: State<'_, AppState>) -> Reply<StatusOut> {
    let excluded = state.error_reporting_excluded;
    let status = off_main(&state, |vault| Ok(vault.status())).await?;
    let mut out = StatusOut {
        kind: "",
        candidates: Vec::new(),
        info: None,
        error_reporting_excluded: excluded,
    };
    out.kind = match status {
        Status::NoVault => "no_vault",
        Status::NeedsRecovery(candidates) => {
            out.candidates = candidates
                .into_iter()
                .map(|Candidate { kind, revision }| CandidateOut {
                    kind: candidate_kind(kind),
                    revision,
                })
                .collect();
            "needs_recovery"
        }
        Status::Locked => "locked",
        Status::Creating => "creating",
        Status::Recovered => "recovered",
        Status::Unlocked(info) => {
            out.info = Some(InfoOut {
                revision: info.revision,
                saved_at: info.saved_at,
                has_recovery: info.has_recovery,
                newer_copy: info.newer_copy,
            });
            "unlocked"
        }
    };
    Ok(out)
}

#[tauri::command]
pub async fn create_begin(
    state: State<'_, AppState>,
    password: Zeroizing<String>,
    with_recovery: bool,
) -> Reply<Option<KeyOut>> {
    off_main(&state, move |vault| {
        Ok(vault
            .create_begin(&password, with_recovery)?
            .map(KeyOut::from))
    })
    .await
}

#[tauri::command]
pub fn create_cancel(state: State<'_, AppState>) {
    state.vault.create_cancel();
}

#[tauri::command]
pub async fn unlock(state: State<'_, AppState>, password: Zeroizing<String>) -> Reply<()> {
    off_main(&state, move |vault| {
        vault.unlock(Secret::Password(&password))
    })
    .await
}

#[tauri::command]
pub async fn unlock_recovery(
    state: State<'_, AppState>,
    recovery_key: Zeroizing<String>,
) -> Reply<()> {
    off_main(&state, move |vault| {
        vault.unlock(Secret::RecoveryKey(&recovery_key))
    })
    .await
}

#[tauri::command]
pub async fn recover_candidate(
    state: State<'_, AppState>,
    candidate: String,
    password: Option<Zeroizing<String>>,
    recovery_key: Option<Zeroizing<String>>,
) -> Reply<()> {
    let kind = match candidate.as_str() {
        "tmp" => CandidateKind::Tmp,
        "prev" => CandidateKind::Prev,
        _ => return Err(SessionError::WrongState.into()),
    };
    off_main(&state, move |vault| {
        let secret = match (&password, &recovery_key) {
            (Some(password), None) => Secret::Password(password),
            (None, Some(key)) => Secret::RecoveryKey(key),
            _ => return Err(SessionError::WrongState),
        };
        vault.recover_candidate(kind, secret)
    })
    .await
}

#[tauri::command]
pub async fn recovery_rekey_begin(
    state: State<'_, AppState>,
    new_password: Zeroizing<String>,
) -> Reply<KeyOut> {
    off_main(&state, move |vault| {
        Ok(vault.recovery_rekey_begin(&new_password)?.into())
    })
    .await
}

#[tauri::command]
pub async fn change_password_begin(
    state: State<'_, AppState>,
    current_password: Zeroizing<String>,
    new_password: Zeroizing<String>,
    new_recovery_key: bool,
) -> Reply<Option<KeyOut>> {
    off_main(&state, move |vault| {
        Ok(vault
            .change_password_begin(&current_password, &new_password, new_recovery_key)?
            .map(KeyOut::from))
    })
    .await
}

/// Oluşturma, parola değiştirme ve kurtarma akışlarının ortak doğrulama ve yazma adımı.
/// `true`: eski anahtarla açılabilen yerel `.prev` kopyası kalmadı.
#[tauri::command]
pub async fn verify_key(state: State<'_, AppState>, groups: Vec<Zeroizing<String>>) -> Reply<bool> {
    if groups.len() > 3 || groups.iter().any(|g| g.len() > MAX_INPUT) {
        return Err(SessionError::InputTooLong.into());
    }
    off_main(&state, move |vault| {
        let answers: Vec<&str> = groups.iter().map(|g| g.as_str()).collect();
        vault.verify(&answers)
    })
    .await
}

/// Yeni anahtar yazılıyorsa sonucu 10 saniyeye kadar bekleyebilir; ana iş parçacığında çalışmaz.
#[tauri::command]
pub async fn lock(state: State<'_, AppState>) -> Reply<()> {
    off_main(&state, |vault| {
        vault.lock();
        Ok(())
    })
    .await
}

/// Kullanıcı etkinliği; kalan saniyeyi döndürür. Kısa bir kilit alır, hızlıdır.
#[tauri::command]
pub fn touch(state: State<'_, AppState>) -> Reply<u64> {
    Ok(state.vault.touch()?.as_secs())
}

/// `vault-locked` ve `vault-late-outcome` olaylarının yükü.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoticeOut {
    flow: Option<&'static str>,
    new_recovery_key: bool,
    outcome: Option<&'static str>,
}

pub fn notice_event(notice: Notice) -> (&'static str, NoticeOut) {
    let (name, detail) = match notice {
        Notice::Locked(detail) => ("vault-locked", detail),
        Notice::LateOutcome(flow, outcome) => ("vault-late-outcome", Some((flow, outcome))),
    };
    let out = match detail {
        None => NoticeOut {
            flow: None,
            new_recovery_key: false,
            outcome: None,
        },
        Some((flow, outcome)) => NoticeOut {
            flow: Some(match flow {
                KeyFlow::Create => "create",
                KeyFlow::PasswordChange { .. } => "password_change",
                KeyFlow::Recovery => "recovery",
            }),
            new_recovery_key: !matches!(
                flow,
                KeyFlow::PasswordChange {
                    new_recovery_key: false
                }
            ),
            outcome: Some(match outcome {
                KeyOutcome::Saved => "saved",
                KeyOutcome::NotSaved => "not_saved",
                KeyOutcome::Unknown => "unknown",
            }),
        },
    };
    (name, out)
}

/// İzin listesi: `build.rs` ve `capabilities/main.json` ile aynı olmalı (test denetler).
#[cfg(test)]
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const MAIN: &str = include_str!("main.rs");
    const BUILD: &str = include_str!("../build.rs");
    const CAPABILITY: &str = include_str!("../capabilities/main.json");

    #[test]
    fn command_lists_agree() {
        for command in COMMANDS {
            assert!(MAIN.contains(&format!("commands::{command},")), "{command}");
            assert!(BUILD.contains(&format!("\"{command}\",")), "{command}");
            let permission = format!("\"allow-{}\"", command.replace('_', "-"));
            assert!(CAPABILITY.contains(&permission), "{command}");
        }
        let handler_lines = MAIN
            .lines()
            .filter(|l| l.trim_start().starts_with("commands::"))
            .count();
        assert_eq!(handler_lines, COMMANDS.len());
        assert_eq!(
            BUILD
                .matches(
                    "\",
"
                )
                .count(),
            COMMANDS.len()
        );
        assert_eq!(CAPABILITY.matches("\"allow-").count(), COMMANDS.len());
    }

    #[test]
    fn errors_carry_code_and_message_only() {
        let json = serde_json::to_string(&CommandError(SessionError::Core(
            vaultkey_core::Error::WrongKeyOrCorrupt,
        )))
        .unwrap();
        assert!(
            json.starts_with(r#"{"code":"wrong_key","message":""#),
            "{json}"
        );
    }
}
