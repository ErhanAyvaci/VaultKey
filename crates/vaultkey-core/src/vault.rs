//! Kasa oturumu: oluşturma, açma, kaydetme ve anahtar değişikliği.
//!
//! Her yazma iki aşamalıdır: `prepare_*` baytları üretir, oturum ancak
//! baytlar kalıcı olarak yazıldıktan sonra `commit` ile ilerler.

use std::fmt;

use crate::content::{Content, Entry};
use crate::crypto::{self, KdfParams, Key};
use crate::format::{self, Header, ParsedFile, Slot, SlotKind};
use crate::password::MasterPassword;
use crate::{Error, RecoveryKey};

pub struct Session {
    header: Header,
    dek: Key,
    content: Content,
    digest: [u8; 32],
}

/// Dosya katmanına verilen iş: yalnızca şifreli veri taşır, sır içermez.
pub struct WriteJob {
    bytes: Vec<u8>,
    base: Option<[u8; 32]>,
    digest: [u8; 32],
}

/// Yazma başarılı olunca oturuma uygulanır. Sır taşır: oturum kilidi altında
/// tutulmalı ve kilitlenince düşürülmelidir.
pub struct PendingCommit {
    next: Session,
    base: [u8; 32],
}

/// `PendingCommit` gibi, ancak yeni kasa için.
pub struct PendingVault(Session);

/// `PendingCommit` gibi, ancak yalnızca kurtarma akışındaki anahtar değişikliği için.
pub struct PendingRecovery(PendingCommit);

/// Her anahtar değişikliğinde kurtarmanın akıbeti açıkça seçilir.
pub enum RecoveryChange<'a> {
    /// Kurtarma kapanır; kâğıttaki anahtar geçersiz olur.
    Disable,
    /// Yeni anahtar geçerli olur; eskisi geçersiz olur.
    Replace(&'a RecoveryKey),
}

/// Kurtarma anahtarıyla açılmış kasa; anahtar değişmeden kullanılamaz.
pub struct RecoveredVault(Session);

macro_rules! opaque_debug {
    ($($name:ident),+) => {$(
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(concat!(stringify!($name), "(gizli)"))
            }
        }
    )+};
}
opaque_debug!(
    Session,
    WriteJob,
    PendingCommit,
    PendingVault,
    PendingRecovery,
    RecoveredVault
);

/// Kimliği doğrulanmamış başlık bilgisi. Yalnızca dosya adaylarını sıralamak ve
/// karşılaştırmak içindir; hiçbir güvenlik kararı buna dayanmaz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileInfo {
    pub vault_id: [u8; 16],
    pub revision: u64,
    /// Anahtar yuvalarının özeti: anahtar değişikliğinden sonra farklıdır.
    pub key_slots_digest: [u8; 32],
}

pub fn peek(file: &[u8]) -> Result<FileInfo, Error> {
    let parsed = format::parse(file)?;
    Ok(FileInfo {
        vault_id: parsed.header.vault_id,
        revision: parsed.header.revision,
        key_slots_digest: crypto::sha256(&[parsed.aad.get(36..).ok_or(Error::Corrupt)?]),
    })
}

/// Dosya katmanının özet denetimi için.
pub fn file_digest(file: &[u8]) -> [u8; 32] {
    crypto::sha256(&[file])
}

pub fn create_vault(
    password: &str,
    recovery: Option<&RecoveryKey>,
    now: u64,
) -> Result<(WriteJob, PendingVault), Error> {
    let password = MasterPassword::new_for_vault(password)?;
    let content = Content {
        saved_at: now,
        entries: Vec::new(),
    };
    let (bytes, session) = rekeyed(
        crypto::random()?,
        1,
        KdfParams::DEFAULT,
        &password,
        recovery,
        content,
    )?;
    let job = WriteJob {
        bytes,
        base: None,
        digest: session.digest,
    };
    Ok((job, PendingVault(session)))
}

impl PendingVault {
    /// Yalnızca baytlar kalıcı olarak yazıldıktan sonra çağrılır.
    pub fn commit(self) -> Session {
        self.0
    }
}

impl WriteJob {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Yazmadan hemen önce diskteki dosyanın sahip olması gereken özet.
    /// `None`: yeni kasa, hedef dosya var olmamalı.
    pub fn base_digest(&self) -> Option<&[u8; 32]> {
        self.base.as_ref()
    }

    /// Yazılan dosya yeniden okununca beklenen özet.
    pub fn digest(&self) -> &[u8; 32] {
        &self.digest
    }
}

impl Session {
    pub fn open(file: &[u8], password: &str) -> Result<Self, Error> {
        let parsed = format::parse(file)?;
        let dek = unwrap_with_password(&parsed.header, &MasterPassword::normalize(password)?)?;
        Self::from_parsed(file, &parsed, dek)
    }

    pub fn open_with_recovery(file: &[u8], key: &RecoveryKey) -> Result<RecoveredVault, Error> {
        let parsed = format::parse(file)?;
        let slot = parsed.header.recovery.ok_or(Error::RecoveryNotEnabled)?;
        let dek = unwrap_with_recovery(&parsed.header.vault_id, &slot, key)?;
        Self::from_parsed(file, &parsed, dek).map(RecoveredVault)
    }

    fn from_parsed(file: &[u8], parsed: &ParsedFile<'_>, dek: Key) -> Result<Self, Error> {
        // DEK açıldıktan sonraki hata parola hatası değildir.
        let plaintext =
            crypto::open(&dek, &parsed.nonce, parsed.aad, parsed.sealed).map_err(|e| match e {
                Error::WrongKeyOrCorrupt => Error::Corrupt,
                other => other,
            })?;
        Ok(Self {
            header: parsed.header,
            dek,
            content: Content::decode(&plaintext)?,
            digest: file_digest(file),
        })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.content.entries
    }

    pub fn saved_at(&self) -> u64 {
        self.content.saved_at
    }

    pub fn revision(&self) -> u64 {
        self.header.revision
    }

    pub fn vault_id(&self) -> &[u8; 16] {
        &self.header.vault_id
    }

    pub fn has_recovery(&self) -> bool {
        self.header.recovery.is_some()
    }

    /// Son okunan veya yazılan dosyanın SHA-256 özeti.
    pub fn digest(&self) -> &[u8; 32] {
        &self.digest
    }

    pub fn prepare_save(
        &self,
        entries: Vec<Entry>,
        now: u64,
    ) -> Result<(WriteJob, PendingCommit), Error> {
        let header = Header {
            revision: self.next_revision()?,
            ..self.header
        };
        let content = Content {
            saved_at: now,
            entries,
        };
        let (bytes, next) = sealed(header, self.dek.clone(), content)?;
        Ok(self.pending(bytes, next))
    }

    /// Parola değişikliği ile kurtarmayı açma, yenileme ve kapatma için tek yol.
    pub fn prepare_key_change(
        &self,
        current_password: &str,
        new_password: &str,
        recovery: RecoveryChange<'_>,
        now: u64,
    ) -> Result<(WriteJob, PendingCommit), Error> {
        let current = MasterPassword::normalize(current_password)?;
        unwrap_with_password(&self.header, &current)?;
        let mut new = MasterPassword::normalize(new_password)?;
        if new.as_bytes() != current.as_bytes() {
            new = MasterPassword::new_for_vault(new_password)?;
        }
        let recovery = match recovery {
            RecoveryChange::Disable => None,
            RecoveryChange::Replace(key) => Some(key),
        };
        self.change_keys(&new, recovery, now)
    }

    /// Yalnızca `pending` bu oturumun şu anki halinden üretildiyse ilerler.
    pub fn commit(&mut self, pending: PendingCommit) -> Result<(), Error> {
        if pending.base != self.digest {
            return Err(Error::StaleWrite);
        }
        *self = pending.next;
        Ok(())
    }

    fn pending(&self, bytes: Vec<u8>, next: Session) -> (WriteJob, PendingCommit) {
        let job = WriteJob {
            bytes,
            base: Some(self.digest),
            digest: next.digest,
        };
        let base = self.digest;
        (job, PendingCommit { next, base })
    }

    fn next_revision(&self) -> Result<u64, Error> {
        self.header
            .revision
            .checked_add(1)
            .ok_or(Error::RevisionOverflow)
    }

    fn change_keys(
        &self,
        password: &MasterPassword,
        recovery: Option<&RecoveryKey>,
        now: u64,
    ) -> Result<(WriteJob, PendingCommit), Error> {
        if let (Some(slot), Some(key)) = (&self.header.recovery, recovery)
            && unwrap_with_recovery(&self.header.vault_id, slot, key).is_ok()
        {
            return Err(Error::RecoveryKeyReused);
        }
        let SlotKind::Password(old) = self.header.password.kind else {
            return Err(Error::Internal);
        };
        let kdf = KdfParams {
            m_kib: old.m_kib.max(KdfParams::DEFAULT.m_kib),
            t: old.t.max(KdfParams::DEFAULT.t),
            p: KdfParams::DEFAULT.p,
        };
        let content = Content {
            saved_at: now,
            entries: self.content.entries.clone(),
        };
        let (bytes, next) = rekeyed(
            self.header.vault_id,
            self.next_revision()?,
            kdf,
            password,
            recovery,
            content,
        )?;
        Ok(self.pending(bytes, next))
    }
}

impl RecoveredVault {
    /// Yeni parola ve yeni kurtarma anahtarı zorunludur.
    pub fn prepare_key_change(
        &self,
        new_password: &str,
        new_recovery: &RecoveryKey,
        now: u64,
    ) -> Result<(WriteJob, PendingRecovery), Error> {
        let password = MasterPassword::new_for_vault(new_password)?;
        match unwrap_with_password(&self.0.header, &password) {
            Ok(_) => return Err(Error::PasswordReused),
            Err(Error::WrongKeyOrCorrupt) => {}
            Err(other) => return Err(other),
        }
        let (job, pending) = self.0.change_keys(&password, Some(new_recovery), now)?;
        Ok((job, PendingRecovery(pending)))
    }

    pub fn commit(mut self, pending: PendingRecovery) -> Result<Session, Error> {
        self.0.commit(pending.0)?;
        Ok(self.0)
    }
}

/// Yeni DEK ve yeni yuvalarla kasayı kurar, sonra her yuvayla yeniden açıp doğrular.
fn rekeyed(
    vault_id: [u8; 16],
    revision: u64,
    kdf: KdfParams,
    password: &MasterPassword,
    recovery: Option<&RecoveryKey>,
    content: Content,
) -> Result<(Vec<u8>, Session), Error> {
    let dek = crypto::random_key()?;
    let salt = crypto::random()?;
    let kek = crypto::password_kek(password.as_bytes(), &salt, kdf)?;
    let password_slot = wrap(&vault_id, SlotKind::Password(kdf), salt, &kek, &dek)?;
    let recovery_slot = match recovery {
        Some(key) => {
            let salt = crypto::random()?;
            let kek = crypto::recovery_kek(key.bytes(), &salt)?;
            Some(wrap(&vault_id, SlotKind::Recovery, salt, &kek, &dek)?)
        }
        None => None,
    };
    let header = Header {
        vault_id,
        revision,
        password: password_slot,
        recovery: recovery_slot,
    };
    let (bytes, session) = sealed(header, dek, content)?;

    let parsed = format::parse(&bytes).map_err(|_| Error::Internal)?;
    let check = |dek: Key| Session::from_parsed(&bytes, &parsed, dek).map(drop);
    // Az önce üretilen dosya açılmıyorsa bu kullanıcının parola hatası değildir.
    let internal = |e| match e {
        Error::OutOfMemory => Error::OutOfMemory,
        _ => Error::Internal,
    };
    unwrap_with_password(&parsed.header, password)
        .and_then(check)
        .map_err(internal)?;
    if let Some(key) = recovery {
        let slot = parsed.header.recovery.ok_or(Error::Internal)?;
        unwrap_with_recovery(&vault_id, &slot, key)
            .and_then(check)
            .map_err(internal)?;
    }
    Ok((bytes, session))
}

fn sealed(header: Header, dek: Key, content: Content) -> Result<(Vec<u8>, Session), Error> {
    let mut body = content.encode()?;
    let nonce = crypto::random()?;
    let mut bytes = header.to_bytes();
    let tag = crypto::seal(&dek, &nonce, &bytes, &mut body)?;
    bytes
        .try_reserve_exact(nonce.len() + body.len() + tag.len())
        .map_err(|_| Error::OutOfMemory)?;
    bytes.extend_from_slice(&nonce);
    bytes.extend_from_slice(&body);
    bytes.extend_from_slice(&tag);
    let digest = file_digest(&bytes);
    let session = Session {
        header,
        dek,
        content,
        digest,
    };
    Ok((bytes, session))
}

fn wrap(
    vault_id: &[u8; 16],
    kind: SlotKind,
    salt: [u8; crypto::SALT_LEN],
    kek: &Key,
    dek: &Key,
) -> Result<Slot, Error> {
    let mut slot = Slot {
        kind,
        salt,
        nonce: crypto::random()?,
        wrapped: [0; 48],
    };
    let mut buffer = dek.clone();
    let tag = crypto::seal(kek, &slot.nonce, &slot.aad(vault_id), buffer.as_mut_slice())?;
    slot.wrapped[..32].copy_from_slice(buffer.as_slice());
    slot.wrapped[32..].copy_from_slice(&tag);
    Ok(slot)
}

fn unwrap_with_password(header: &Header, password: &MasterPassword) -> Result<Key, Error> {
    let slot = &header.password;
    let SlotKind::Password(kdf) = slot.kind else {
        return Err(Error::Internal);
    };
    let kek = crypto::password_kek(password.as_bytes(), &slot.salt, kdf)?;
    unwrap_dek(&header.vault_id, slot, &kek)
}

fn unwrap_with_recovery(vault_id: &[u8; 16], slot: &Slot, key: &RecoveryKey) -> Result<Key, Error> {
    let kek = crypto::recovery_kek(key.bytes(), &slot.salt)?;
    unwrap_dek(vault_id, slot, &kek)
}

fn unwrap_dek(vault_id: &[u8; 16], slot: &Slot, kek: &Key) -> Result<Key, Error> {
    let plain = crypto::open(kek, &slot.nonce, &slot.aad(vault_id), &slot.wrapped)?;
    let mut dek = Key::default();
    if plain.len() != dek.len() {
        return Err(Error::Corrupt);
    }
    dek.copy_from_slice(&plain);
    Ok(dek)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::MAX_FILE_LEN;
    use crate::format::MAX_PLAINTEXT_LEN;

    const PW: &str = "mavi kedi uzun yol";

    fn entry(id: usize, notes: usize) -> Entry {
        Entry {
            id: format!("{id:032x}"),
            title: "Örnek".to_string().into(),
            username: "deneme".to_string().into(),
            password: "sentetik-deger".to_string().into(),
            website: "https://example.invalid".to_string().into(),
            notes: "n".repeat(notes).into(),
            tags: vec!["test".to_string().into()],
            created_at: 1,
            updated_at: 2,
        }
    }

    fn vault(id: u8, revision: u64, kdf: KdfParams, entries: Vec<Entry>) -> (Vec<u8>, Session) {
        let password = MasterPassword::normalize(PW).unwrap();
        let content = Content {
            saved_at: 1_700_000_001,
            entries,
        };
        rekeyed([id; 16], revision, kdf, &password, None, content).unwrap()
    }

    fn kdf(m_mib: u32, t: u32, p: u32) -> KdfParams {
        KdfParams {
            m_kib: m_mib * 1024,
            t,
            p,
        }
    }

    #[test]
    fn key_change_never_lowers_kdf() {
        for (old, expected) in [
            (kdf(64, 3, 2), kdf(128, 3, 1)),
            (kdf(256, 4, 1), kdf(256, 4, 1)),
        ] {
            let (bytes, _) = vault(1, 1, old, vec![]);
            let session = Session::open(&bytes, PW).unwrap();
            let (_, pending) = session
                .prepare_key_change(PW, PW, RecoveryChange::Disable, 2)
                .unwrap();
            assert_eq!(
                pending.next.header.password.kind,
                SlotKind::Password(expected)
            );
        }
    }

    #[test]
    fn revision_overflow_stops() {
        let (_, session) = vault(1, u64::MAX, KdfParams::DEFAULT, vec![]);
        assert_eq!(
            session.prepare_save(vec![], 2).map(|_| ()),
            Err(Error::RevisionOverflow)
        );
    }

    #[test]
    fn slot_is_bound_to_its_vault_id() {
        let (_, session) = vault(1, 1, KdfParams::DEFAULT, vec![]);
        let password = MasterPassword::normalize(PW).unwrap();
        let mut header = session.header;
        assert!(unwrap_with_password(&header, &password).is_ok());
        header.vault_id = [2; 16];
        assert_eq!(
            unwrap_with_password(&header, &password).map(|_| ()),
            Err(Error::WrongKeyOrCorrupt)
        );
    }

    #[test]
    fn full_vault_can_still_gain_recovery() {
        let size = |entries| {
            let content = Content {
                saved_at: 1_700_000_001,
                entries,
            };
            content.encode().map(|b| b.len())
        };
        let one = size(vec![entry(0, 65_536)]).unwrap();
        let step = size(vec![entry(0, 65_536), entry(1, 65_536)]).unwrap() - one;
        let count = (MAX_PLAINTEXT_LEN - one) / step;
        let mut entries: Vec<Entry> = (0..=count).map(|i| entry(i, 65_536)).collect();
        // Kalan boşluk bir kayda yetmeyebilir; son iki kayıtla tam sınıra getirilir.
        entries.pop();
        entries.push(entry(count, 30_000));
        entries.push(entry(count + 1, 0));
        let rest = MAX_PLAINTEXT_LEN - size(entries.clone()).unwrap();
        let first = rest.min(35_536);
        entries[count] = entry(count, 30_000 + first);
        entries[count + 1] = entry(count + 1, rest - first);
        assert_eq!(size(entries.clone()).unwrap(), MAX_PLAINTEXT_LEN);

        let (bytes, session) = vault(1, 1, KdfParams::DEFAULT, entries.clone());
        assert_eq!(bytes.len(), MAX_FILE_LEN - 104);
        let key = RecoveryKey::generate().unwrap();
        // saved_at aynı basamak sayısında kalmalı.
        let (job, _) = session
            .prepare_key_change(PW, PW, RecoveryChange::Replace(&key), 1_700_000_002)
            .unwrap();
        assert_eq!(job.bytes().len(), MAX_FILE_LEN);

        entries[count + 1].title.push('x');
        assert_eq!(
            session.prepare_save(entries, 1_700_000_002).map(|_| ()),
            Err(Error::VaultFull)
        );
    }

    /// Yeni uyumluluk vektörü üretir: `cargo test print_vector -- --ignored --nocapture`.
    /// Biçim dondurulduktan sonra var olan vektör değiştirilmez, yenisi eklenir.
    #[test]
    #[ignore = "yalnızca vektör üretmek için"]
    fn print_vector() {
        let (bytes, _) = vault(7, 2, kdf(64, 4, 2), vec![entry(1, 3)]);
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        println!("VEKTOR\n{PW}\n\n{hex}");
    }
}
