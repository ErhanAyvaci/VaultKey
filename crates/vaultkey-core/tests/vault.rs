//! Genel API testleri. Tüm parolalar ve kayıtlar uydurmadır.
#![allow(clippy::unwrap_used)]

use vaultkey_core::{
    Entry, Error, MAX_FILE_LEN, RecoveryChange, RecoveryKey, Session, create_vault, file_digest,
    new_entry_id, peek,
};

const PW: &str = "mavi kedi uzun yol";
const PW2: &str = "yeşil masa kısa gün";

fn entry(title: &str) -> Entry {
    Entry {
        id: new_entry_id().unwrap(),
        title: title.to_string().into(),
        username: "deneme".to_string().into(),
        password: "sentetik-\"parola\"-ş".to_string().into(),
        website: "https://example.invalid".to_string().into(),
        notes: "satır 1\nsatır 2".to_string().into(),
        tags: vec!["test".to_string().into()],
        created_at: 1,
        updated_at: 1,
    }
}

fn err<T>(r: Result<T, Error>) -> Error {
    r.map(|_| ()).unwrap_err()
}

#[test]
fn create_save_reopen() {
    let mut session = create_vault(PW, None, 10).unwrap().1.commit();
    assert_eq!((session.revision(), session.has_recovery()), (1, false));
    let (job, pending) = session.prepare_save(vec![entry("Bir")], 20).unwrap();
    let bytes = job.bytes().to_vec();
    assert_eq!(job.base_digest(), Some(session.digest()));
    assert_eq!(*job.digest(), file_digest(&bytes));
    assert!(
        session.entries().is_empty(),
        "commit öncesi oturum ilerlememeli"
    );
    session.commit(pending).unwrap();

    let reopened = Session::open(&bytes, PW).unwrap();
    assert_eq!(reopened.entries(), session.entries());
    assert_eq!(reopened.digest(), session.digest());
    assert_eq!((reopened.revision(), reopened.saved_at()), (2, 20));
    assert_eq!(err(Session::open(&bytes, PW2)), Error::WrongKeyOrCorrupt);
    let key = RecoveryKey::generate().unwrap();
    assert_eq!(
        err(Session::open_with_recovery(&bytes, &key)),
        Error::RecoveryNotEnabled
    );
    for secret in ["sentetik", "deneme", "example.invalid"] {
        assert!(!bytes.windows(secret.len()).any(|w| w == secret.as_bytes()));
    }
}

#[test]
fn peek_tracks_revision_and_key_slots() {
    let mut session = create_vault(PW, None, 1).unwrap().1.commit();
    let (first, pending) = session.prepare_save(vec![], 2).unwrap();
    session.commit(pending).unwrap();
    let (second, pending) = session.prepare_save(vec![], 3).unwrap();
    session.commit(pending).unwrap();
    let (rekeyed, _) = session
        .prepare_key_change(PW, PW2, RecoveryChange::Disable, 4)
        .unwrap();
    let [a, b, c] = [&first, &second, &rekeyed].map(|j| peek(j.bytes()).unwrap());
    assert_eq!((a.vault_id, a.revision + 1), (b.vault_id, b.revision));
    assert_eq!(a.key_slots_digest, b.key_slots_digest);
    assert_ne!(b.key_slots_digest, c.key_slots_digest);
    assert_eq!(peek(b"VAULTKEY").map(|_| ()), Err(Error::Corrupt));
}

#[test]
fn saves_use_fresh_nonce_and_stale_write_is_rejected() {
    let mut session = create_vault(PW, None, 1).unwrap().1.commit();
    let (a, pending_a) = session.prepare_save(vec![], 2).unwrap();
    let (b, pending_b) = session.prepare_save(vec![], 2).unwrap();
    assert_ne!(a.bytes()[140..164], b.bytes()[140..164]);
    session.commit(pending_a).unwrap();
    assert_eq!(err(session.commit(pending_b)), Error::StaleWrite);
    assert_eq!(session.revision(), 2);
}

#[test]
fn every_tampered_byte_fails_closed() {
    let key = RecoveryKey::generate().unwrap();
    let (new, _) = create_vault(PW, Some(&key), 1).unwrap();
    let bytes = new.bytes();
    let body = 36 + 2 * 104;
    // Kurtarma yolu hızlıdır; parola yuvası dahil her bayt gövde AAD'siyle de korunur.
    for i in 0..bytes.len() {
        let mut bad = bytes.to_vec();
        bad[i] ^= 1;
        assert!(Session::open_with_recovery(&bad, &key).is_err(), "bayt {i}");
        assert!(Session::open_with_recovery(&bytes[..i], &key).is_err());
    }
    let mut extra = bytes.to_vec();
    extra.push(0);
    assert_eq!(
        err(Session::open_with_recovery(&extra, &key)),
        Error::Corrupt
    );
    for (i, expected) in [
        (36 + 16, Error::WrongKeyOrCorrupt), // tuz
        (36 + 32, Error::WrongKeyOrCorrupt), // yuva nonce
        (36 + 56, Error::WrongKeyOrCorrupt), // sarılmış DEK
        (28, Error::Corrupt),                // revizyon
        (36 + 104 + 16, Error::Corrupt),     // kurtarma yuvası
        (body, Error::Corrupt),              // gövde nonce
        (body + 24, Error::Corrupt),         // gövde
    ] {
        let mut bad = bytes.to_vec();
        bad[i] ^= 1;
        assert_eq!(err(Session::open(&bad, PW)), expected, "bayt {i}");
    }
}

#[test]
fn malformed_header_is_rejected() {
    let (new, _) = create_vault(PW, None, 1).unwrap();
    let patched = |at: usize, value: &[u8]| {
        let mut bad = new.bytes().to_vec();
        bad[at..at + value.len()].copy_from_slice(value);
        err(Session::open(&bad, PW))
    };
    assert_eq!(patched(0, b"X"), Error::Corrupt);
    assert_eq!(patched(8, &2u16.to_le_bytes()), Error::UnsupportedVersion);
    for (at, value) in [(10, 0), (10, 3), (11, 1), (36, 2), (37, 2), (38, 1)] {
        assert_eq!(patched(at, &[value]), Error::Corrupt, "bayt {at}");
    }
    for (at, value) in [(40, u32::MAX), (40, 8), (44, 1), (48, 0)] {
        assert_eq!(
            patched(at, &value.to_le_bytes()),
            Error::KdfParamsOutOfBounds
        );
    }
    assert_eq!(
        err(Session::open(&vec![0; MAX_FILE_LEN + 1], PW)),
        Error::Corrupt
    );
}

#[test]
fn key_change_revokes_old_secrets() {
    let old_key = RecoveryKey::generate().unwrap();
    let mut session = create_vault(PW, Some(&old_key), 1).unwrap().1.commit();
    let (saved, pending) = session.prepare_save(vec![entry("Bir")], 2).unwrap();
    let old_bytes = saved.bytes().to_vec();
    session.commit(pending).unwrap();

    let new_key = RecoveryKey::generate().unwrap();
    assert_eq!(
        err(session.prepare_key_change(PW2, PW2, RecoveryChange::Disable, 3)),
        Error::WrongKeyOrCorrupt
    );
    assert_eq!(
        err(session.prepare_key_change(PW, "kisa", RecoveryChange::Disable, 3)),
        Error::PasswordTooShort
    );
    assert_eq!(
        err(session.prepare_key_change(PW, PW2, RecoveryChange::Replace(&old_key), 3)),
        Error::RecoveryKeyReused
    );
    let (change, pending) = session
        .prepare_key_change(PW, PW2, RecoveryChange::Replace(&new_key), 3)
        .unwrap();
    let bytes = change.bytes().to_vec();
    session.commit(pending).unwrap();

    assert_eq!(err(Session::open(&bytes, PW)), Error::WrongKeyOrCorrupt);
    assert_eq!(
        err(Session::open_with_recovery(&bytes, &old_key)),
        Error::WrongKeyOrCorrupt
    );
    assert_eq!(Session::open(&bytes, PW2).unwrap().entries().len(), 1);
    assert!(Session::open_with_recovery(&bytes, &new_key).is_ok());
    // Belgelenen sınır: eski kopya eski parolayla açılır.
    assert!(Session::open(&old_bytes, PW).is_ok());

    // Aynı parolayla kurtarmayı kapatma.
    let (off, _) = session
        .prepare_key_change(PW2, PW2, RecoveryChange::Disable, 4)
        .unwrap();
    assert_eq!(
        err(Session::open_with_recovery(off.bytes(), &new_key)),
        Error::RecoveryNotEnabled
    );
}

#[test]
fn recovery_forces_new_password_and_key() {
    let key = RecoveryKey::generate().unwrap();
    let (new, _) = create_vault(PW, Some(&key), 1).unwrap();
    let typed = RecoveryKey::parse(&key.to_display()).unwrap();
    let recovered = Session::open_with_recovery(new.bytes(), &typed).unwrap();
    assert_eq!(
        err(recovered.prepare_key_change(PW2, &key, 2)),
        Error::RecoveryKeyReused
    );
    let next = RecoveryKey::generate().unwrap();
    assert_eq!(
        err(recovered.prepare_key_change(PW, &next, 2)),
        Error::PasswordReused
    );
    let (change, pending) = recovered.prepare_key_change(PW2, &next, 2).unwrap();
    let bytes = change.bytes().to_vec();
    assert_eq!(recovered.commit(pending).unwrap().revision(), 2);
    assert!(Session::open(&bytes, PW2).is_ok());

    // Başka bir dosya durumundan üretilen değişiklik uygulanamaz.
    let first = Session::open_with_recovery(&bytes, &next).unwrap();
    let other = Session::open_with_recovery(new.bytes(), &key).unwrap();
    let (_, stale) = other.prepare_key_change(PW2, &next, 3).unwrap();
    assert_eq!(err(first.commit(stale)), Error::StaleWrite);
}

#[test]
fn debug_output_hides_everything() {
    let key = RecoveryKey::generate().unwrap();
    let (new, _) = create_vault(PW, Some(&key), 1).unwrap();
    assert_eq!(
        format!("{new:?} {key:?}"),
        "WriteJob(gizli) RecoveryKey(gizli)"
    );
}

fn vector(text: &str) -> (&str, &str, Vec<u8>) {
    let mut lines = text.lines();
    let mut next = || lines.next().unwrap();
    let (password, recovery, hex) = (next(), next(), next());
    let bytes = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    (password, recovery, bytes)
}

fn assert_vector_entry(session: &Session, id: &str, notes: &str) {
    assert_eq!((session.revision(), session.saved_at()), (2, 1_700_000_001));
    let expected = Entry {
        id: id.into(),
        title: "Örnek".to_string().into(),
        username: "deneme".to_string().into(),
        password: "sentetik-deger".to_string().into(),
        website: "https://example.invalid".to_string().into(),
        notes: notes.to_string().into(),
        tags: vec!["test".to_string().into()],
        created_at: 1,
        updated_at: 2,
    };
    assert!(session.entries() == [expected]);
}

#[test]
fn opens_fixed_v1_vectors() {
    let (password, recovery, bytes) = vector(include_str!("vectors/v1.txt"));
    let session = Session::open(&bytes, password).unwrap();
    assert_vector_entry(
        &session,
        "000102030405060708090a0b0c0d0e0f",
        "satır 1\nsatır 2",
    );
    let key = RecoveryKey::parse(recovery).unwrap();
    assert!(Session::open_with_recovery(&bytes, &key).is_ok());

    // Tek yuva, m=64 MiB, t=4, p=2.
    let (password, _, bytes) = vector(include_str!("vectors/v1-single.txt"));
    let session = Session::open(&bytes, password).unwrap();
    assert!(!session.has_recovery());
    assert_vector_entry(&session, "00000000000000000000000000000001", "nnn");
}
