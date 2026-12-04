//! VaultKey kasa çekirdeği. Tasarım: `docs/PHASE2_DESIGN.md`.
//!
//! Yalnızca bayt dizileri üzerinde çalışır; dosya, saat, ağ ve Tauri bilmez.

#![forbid(unsafe_code)]

mod content;
mod crypto;
mod error;
mod format;
mod password;
mod recovery;
mod vault;

pub use content::{Entry, SecretText, new_entry_id};
pub use error::Error;
pub use format::MAX_FILE_LEN;
pub use recovery::RecoveryKey;
pub use vault::{
    FileInfo, PendingCommit, PendingRecovery, PendingVault, RecoveredVault, RecoveryChange,
    Session, WriteJob, create_vault, file_digest, peek,
};
