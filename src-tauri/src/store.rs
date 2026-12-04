//! Kasa dosyasının diskteki hali. Tasarım: `docs/PHASE3_DESIGN.md` "Dosya katmanı".
//!
//! Bu modül şifre çözmez ve sır görmez; yalnızca şifreli baytları güvenli yazar.

use std::fmt;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant};

use vaultkey_core::{Error, FileInfo, MAX_FILE_LEN, WriteJob, file_digest, peek};

/// `peek` için yeterli bayt: başlık, iki yuva, nonce ve etiket.
const PEEK_LEN: u64 = 36 + 2 * 104 + 24 + 16;
const RETRY_FOR: Duration = Duration::from_secs(2);
const RETRY_STEP: Duration = Duration::from_millis(50);
/// Erişim reddedildi, paylaşım ihlali, kilit ihlali: antivirüs veya eşitleme araçları.
const RETRYABLE: [i32; 3] = [5, 32, 33];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreError {
    AlreadyOpen,
    AlreadyExists,
    Changed,
    NewerCopyFound,
    TooLarge,
    Missing,
    Io,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::AlreadyOpen => "VaultKey zaten açık.",
            Self::AlreadyExists => "Bu konumda zaten bir kasa var.",
            Self::Changed => "Kasa dosyası başka bir yerden değiştirilmiş; işlem durduruldu.",
            Self::NewerCopyFound => "Kaydedilmemiş daha yeni bir kasa kopyası bulundu.",
            Self::TooLarge => "Kasa dosyası izin verilenden büyük.",
            Self::Missing => "Kasa dosyası bulunamadı.",
            Self::Io => "Kasa dosyası okunamadı veya yazılamadı.",
        })
    }
}

impl std::error::Error for StoreError {}

impl From<io::Error> for StoreError {
    fn from(_: io::Error) -> Self {
        Self::Io
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandidateKind {
    /// Taşınamamış son yazma.
    Tmp,
    /// Bir önceki sürüm.
    Prev,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate {
    pub kind: CandidateKind,
    pub revision: u64,
}

pub struct Store {
    main: PathBuf,
    tmp: PathBuf,
    prev: PathBuf,
    prev_tmp: PathBuf,
    dir: PathBuf,
    writer: Mutex<()>,
    /// Bu sürecin taşıyamadığı son `.tmp`'nin özeti: kaynağı bilindiği için silinebilir.
    abandoned: Mutex<Option<[u8; 32]>>,
    _lock: File,
}

impl Store {
    /// Klasörü hazırlar ve süreçler arası kilidi alır; kilit `Store` yaşadıkça tutulur.
    pub fn open(dir: &Path) -> Result<Self, StoreError> {
        fs::create_dir_all(dir)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("kasa.vkey.lock"))?;
        lock.try_lock().map_err(|e| match e {
            TryLockError::WouldBlock => StoreError::AlreadyOpen,
            TryLockError::Error(_) => StoreError::Io,
        })?;
        let path = |name: &str| dir.join(name);
        Ok(Self {
            main: path("kasa.vkey"),
            tmp: path("kasa.vkey.tmp"),
            prev: path("kasa.vkey.prev"),
            prev_tmp: path("kasa.vkey.prev.tmp"),
            dir: dir.to_path_buf(),
            writer: Mutex::new(()),
            abandoned: Mutex::new(None),
            _lock: lock,
        })
    }

    pub fn read_main(&self) -> Result<Option<Vec<u8>>, StoreError> {
        read_limited(&self.main)
    }

    /// Asıl dosyanın kimliği doğrulanmamış başlığı; dosyanın tamamı okunmaz.
    pub fn main_info(&self) -> Result<Option<Result<FileInfo, Error>>, StoreError> {
        Ok(read_prefix(&self.main)?.map(|bytes| peek(&bytes)))
    }

    /// `WriteJob`'u PHASE2/PHASE3 sırasıyla yazar. Hata halinde asıl dosya değişmez.
    pub fn write(&self, job: &WriteJob) -> Result<(), StoreError> {
        let _writer = self.writer.lock().map_err(|_| StoreError::Io)?;
        match job.base_digest() {
            None => self.write_new(job),
            Some(base) => self.write_existing(job, base),
        }
    }

    fn write_new(&self, job: &WriteJob) -> Result<(), StoreError> {
        if self.main.try_exists()? {
            return Err(StoreError::AlreadyExists);
        }
        self.prepare_tmp(job, None)?;
        // `hard_link` hedef varsa başarısız olur; `rename` gibi üzerine yazmaz.
        let linked = fs::hard_link(&self.tmp, &self.main).map_err(|e| match e.kind() {
            io::ErrorKind::AlreadyExists => StoreError::AlreadyExists,
            _ => StoreError::Io,
        });
        if linked.is_err() {
            // Az önce yazıp doğruladığımız `.tmp`: kalırsa sahte kurtarma adayı olur.
            let _ = fs::remove_file(&self.tmp);
        }
        linked?;
        remove_if_exists(&self.tmp)?;
        Ok(())
    }

    fn write_existing(&self, job: &WriteJob, base: &[u8; 32]) -> Result<(), StoreError> {
        let current = read_limited(&self.main)?.ok_or(StoreError::Missing)?;
        if file_digest(&current) != *base {
            return Err(StoreError::Changed);
        }
        // `.prev.tmp` her zaman eski bir asıl dosyanın kopyasıdır; silinebilir.
        remove_if_exists(&self.prev_tmp)?;
        write_verified(&self.prev_tmp, &current, base)?;
        retry(|| fs::rename(&self.prev_tmp, &self.prev))?;
        self.prepare_tmp(job, Some(&current))?;
        let result = self.move_tmp_over_main(base);
        if result.is_err() {
            self.set_abandoned(Some(*job.digest()));
        }
        result
    }

    fn move_tmp_over_main(&self, base: &[u8; 32]) -> Result<(), StoreError> {
        let start = Instant::now();
        loop {
            if read_limited(&self.main)?.map(|b| file_digest(&b)) != Some(*base) {
                return Err(StoreError::Changed);
            }
            match fs::rename(&self.tmp, &self.main) {
                Ok(()) => return Ok(()),
                Err(e) if is_retryable(&e) && start.elapsed() < RETRY_FOR => sleep(RETRY_STEP),
                Err(_) => return Err(StoreError::Io),
            }
        }
    }

    fn set_abandoned(&self, digest: Option<[u8; 32]>) {
        if let Ok(mut slot) = self.abandoned.lock() {
            *slot = digest;
        }
    }

    /// `.tmp`'yi yazar. Kalıntı `.tmp` daha yeni bir kayıt olabilir: o zaman silinmez.
    fn prepare_tmp(&self, job: &WriteJob, current: Option<&[u8]>) -> Result<(), StoreError> {
        match write_verified(&self.tmp, job.bytes(), job.digest()) {
            Err(StoreError::AlreadyExists) => {
                if self.tmp_is_newer(current)? {
                    return Err(StoreError::NewerCopyFound);
                }
                remove_if_exists(&self.tmp)?;
                write_verified(&self.tmp, job.bytes(), job.digest())
            }
            other => other,
        }
    }

    /// Asıl dosya yokken geçerli her `.tmp`, varken aynı kasanın daha yüksek revizyonu.
    fn tmp_is_newer(&self, current: Option<&[u8]>) -> Result<bool, StoreError> {
        let Ok(Some(tmp)) = read_limited(&self.tmp) else {
            return Ok(false);
        };
        let abandoned = self.abandoned.lock().map_err(|_| StoreError::Io)?;
        if *abandoned == Some(file_digest(&tmp)) {
            return Ok(false);
        }
        drop(abandoned);
        let Ok(tmp) = peek(&tmp) else {
            return Ok(false);
        };
        Ok(match current.map(peek) {
            None => true,
            Some(Ok(main)) => tmp.vault_id == main.vault_id && tmp.revision > main.revision,
            Some(Err(_)) => true,
        })
    }

    /// Kurtarılabilecek kopyalar, en yüksek revizyon önce.
    pub fn candidates(&self) -> Vec<Candidate> {
        let mut out: Vec<Candidate> = [CandidateKind::Tmp, CandidateKind::Prev]
            .into_iter()
            .filter_map(|kind| {
                let bytes = read_prefix(self.candidate_path(kind)).ok()??;
                let info = peek(&bytes).ok()?;
                Some(Candidate {
                    kind,
                    revision: info.revision,
                })
            })
            .collect();
        out.sort_by_key(|c| std::cmp::Reverse(c.revision));
        out
    }

    pub fn read_candidate(&self, kind: CandidateKind) -> Result<Vec<u8>, StoreError> {
        read_limited(self.candidate_path(kind))?.ok_or(StoreError::Missing)
    }

    /// Tamamen çözülmüş adayı asıl ada koyar. Var olan asıl dosya silinmez, saklanır.
    pub fn restore_candidate(
        &self,
        kind: CandidateKind,
        expected: &[u8; 32],
    ) -> Result<(), StoreError> {
        let _writer = self.writer.lock().map_err(|_| StoreError::Io)?;
        let path = self.candidate_path(kind);
        let bytes = read_limited(path)?.ok_or(StoreError::Missing)?;
        if file_digest(&bytes) != *expected {
            return Err(StoreError::Changed);
        }
        if self.main.try_exists()? {
            self.set_aside_main()?;
        }
        fs::hard_link(path, &self.main)?;
        if kind == CandidateKind::Tmp {
            remove_if_exists(&self.tmp)?;
        }
        Ok(())
    }

    /// Asıl dosyayı ezmeden `kasa.vkey.broken-N` olarak saklar. Bu kopyalar eski
    /// parolayla açılabilir; Aşama 5'te yerel kopyalar listesine girer.
    fn set_aside_main(&self) -> Result<(), StoreError> {
        for i in 1..=99 {
            let broken = self.dir.join(format!("kasa.vkey.broken-{i}"));
            match fs::hard_link(&self.main, &broken) {
                Ok(()) => return retry(|| fs::remove_file(&self.main)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(_) => return Err(StoreError::Io),
            }
        }
        Err(StoreError::Io)
    }

    /// Başarılı kilit açmadan sonra kalıntıları temizler.
    /// `true`: aynı kasanın daha yeni, kaydedilmemiş bir kopyası var.
    pub fn after_unlock(&self, main: &[u8]) -> Result<bool, StoreError> {
        let _writer = self.writer.lock().map_err(|_| StoreError::Io)?;
        let newer = self.tmp_is_newer(Some(main))?;
        if !newer {
            remove_if_exists(&self.tmp)?;
        }
        remove_if_exists(&self.prev_tmp)?;
        let info = peek(main).map_err(|_| StoreError::Io)?;
        if let Ok(Some(prev)) = read_limited(&self.prev)
            && let Ok(prev) = peek(&prev)
            && prev.vault_id == info.vault_id
            && prev.key_slots_digest != info.key_slots_digest
        {
            remove_if_exists(&self.prev)?;
        }
        Ok(newer)
    }

    /// Anahtar değişikliğinden sonra eski anahtarla açılabilen yerel kopyayı siler.
    pub fn remove_prev(&self) -> Result<(), StoreError> {
        let _writer = self.writer.lock().map_err(|_| StoreError::Io)?;
        remove_if_exists(&self.prev)
    }

    fn candidate_path(&self, kind: CandidateKind) -> &Path {
        match kind {
            CandidateKind::Tmp => &self.tmp,
            CandidateKind::Prev => &self.prev,
        }
    }
}

fn read_limited(path: &Path) -> Result<Option<Vec<u8>>, StoreError> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(StoreError::Io),
    };
    let mut bytes = Vec::new();
    file.take(MAX_FILE_LEN as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_FILE_LEN {
        return Err(StoreError::TooLarge);
    }
    Ok(Some(bytes))
}

/// Yalnızca `peek` için gereken baştaki baytları okur.
fn read_prefix(path: &Path) -> Result<Option<Vec<u8>>, StoreError> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(StoreError::Io),
    };
    if file.metadata()?.len() > MAX_FILE_LEN as u64 {
        return Err(StoreError::TooLarge);
    }
    let mut bytes = Vec::new();
    file.take(PEEK_LEN).read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}

/// Yeni dosya oluşturur (var olanın üzerine yazmaz), diske boşaltır ve geri okuyup doğrular.
fn write_verified(path: &Path, bytes: &[u8], digest: &[u8; 32]) -> Result<(), StoreError> {
    let mut file = match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            return Err(StoreError::AlreadyExists);
        }
        Err(_) => return Err(StoreError::Io),
    };
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let verified = written.is_ok()
        && read_limited(path)
            .ok()
            .flatten()
            .is_some_and(|b| file_digest(&b) == *digest);
    if verified {
        Ok(())
    } else {
        let _ = fs::remove_file(path);
        Err(StoreError::Io)
    }
}

fn remove_if_exists(path: &Path) -> Result<(), StoreError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(StoreError::Io),
    }
}

fn is_retryable(e: &io::Error) -> bool {
    e.raw_os_error()
        .is_some_and(|code| RETRYABLE.contains(&code))
}

fn retry(mut op: impl FnMut() -> io::Result<()>) -> Result<(), StoreError> {
    let start = Instant::now();
    loop {
        match op() {
            Ok(()) => return Ok(()),
            Err(e) if is_retryable(&e) && start.elapsed() < RETRY_FOR => sleep(RETRY_STEP),
            Err(_) => return Err(StoreError::Io),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use vaultkey_core::{PendingVault, RecoveryChange, Session, create_vault, new_entry_id};

    const PW: &str = "mavi kedi uzun yol";

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let dir =
                std::env::temp_dir().join(format!("vaultkey-test-{}", new_entry_id().unwrap()));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
        fn file(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn created(store: &Store) -> Session {
        let (job, pending): (WriteJob, PendingVault) = create_vault(PW, None, 1).unwrap();
        store.write(&job).unwrap();
        pending.commit()
    }

    fn save(store: &Store, session: &mut Session, now: u64) -> Vec<u8> {
        let (job, pending) = session.prepare_save(vec![], now).unwrap();
        store.write(&job).unwrap();
        session.commit(pending).unwrap();
        job.bytes().to_vec()
    }

    #[test]
    fn second_store_cannot_open_same_folder() {
        let dir = TempDir::new();
        let _first = Store::open(&dir.0).unwrap();
        assert_eq!(Store::open(&dir.0).err(), Some(StoreError::AlreadyOpen));
    }

    #[test]
    fn new_vault_never_overwrites() {
        let dir = TempDir::new();
        let store = Store::open(&dir.0).unwrap();
        let session = created(&store);
        let on_disk = store.read_main().unwrap().unwrap();
        assert_eq!(file_digest(&on_disk), *session.digest());
        assert!(!dir.file("kasa.vkey.tmp").exists());

        let (job, _) = create_vault(PW, None, 2).unwrap();
        assert_eq!(store.write(&job), Err(StoreError::AlreadyExists));
        // Hedef, denetimden sonra ortaya çıksa da `hard_link` üzerine yazmaz.
        fs::remove_file(dir.file("kasa.vkey")).unwrap();
        fs::write(dir.file("kasa.vkey"), b"baska").unwrap();
        let tmp = dir.file("kasa.vkey.tmp");
        fs::write(&tmp, job.bytes()).unwrap();
        assert_eq!(
            fs::hard_link(&tmp, dir.file("kasa.vkey"))
                .unwrap_err()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(dir.file("kasa.vkey")).unwrap(), b"baska");
    }

    #[test]
    fn save_keeps_previous_version_and_rejects_changed_file() {
        let dir = TempDir::new();
        let store = Store::open(&dir.0).unwrap();
        let mut session = created(&store);
        let first = store.read_main().unwrap().unwrap();
        let second = save(&store, &mut session, 2);
        assert_eq!(fs::read(dir.file("kasa.vkey.prev")).unwrap(), first);
        assert_eq!(store.read_main().unwrap().unwrap(), second);

        let (job, _) = session.prepare_save(vec![], 3).unwrap();
        fs::write(dir.file("kasa.vkey"), b"degisti").unwrap();
        assert_eq!(store.write(&job), Err(StoreError::Changed));
        assert_eq!(fs::read(dir.file("kasa.vkey")).unwrap(), b"degisti");
        assert_eq!(fs::read(dir.file("kasa.vkey.prev")).unwrap(), first);
    }

    #[test]
    fn leftover_tmp_is_removed_unless_newer() {
        let dir = TempDir::new();
        let store = Store::open(&dir.0).unwrap();
        let mut session = created(&store);
        save(&store, &mut session, 2);

        // Eski veya bozuk kalıntı: silinir, kayıt sürer.
        fs::write(dir.file("kasa.vkey.tmp"), b"yarim").unwrap();
        save(&store, &mut session, 3);

        // Daha yüksek revizyonlu kalıntı: korunur.
        let (newer, _) = session.prepare_save(vec![], 4).unwrap();
        let (ahead, _) = session.prepare_save(vec![], 5).unwrap();
        fs::write(dir.file("kasa.vkey.tmp"), ahead.bytes()).unwrap();
        assert_eq!(store.write(&newer), Err(StoreError::NewerCopyFound));
        assert_eq!(fs::read(dir.file("kasa.vkey.tmp")).unwrap(), ahead.bytes());
        let main = store.read_main().unwrap().unwrap();
        assert!(store.after_unlock(&main).unwrap());
        assert!(dir.file("kasa.vkey.tmp").exists());
    }

    #[test]
    fn own_failed_tmp_does_not_block_next_save() {
        let dir = TempDir::new();
        let store = Store::open(&dir.0).unwrap();
        let mut session = created(&store);
        save(&store, &mut session, 2);
        let (failed, _) = session.prepare_save(vec![], 3).unwrap();
        // Taşıma başarısız olmuş gibi: geçerli, daha yüksek revizyonlu .tmp kalır.
        fs::write(dir.file("kasa.vkey.tmp"), failed.bytes()).unwrap();
        store.set_abandoned(Some(*failed.digest()));
        save(&store, &mut session, 4);
        assert!(!dir.file("kasa.vkey.tmp").exists());
    }

    #[test]
    fn after_unlock_cleans_up_by_rules() {
        let dir = TempDir::new();
        let store = Store::open(&dir.0).unwrap();
        let mut session = created(&store);
        save(&store, &mut session, 2);
        fs::write(dir.file("kasa.vkey.prev.tmp"), b"x").unwrap();
        fs::write(dir.file("kasa.vkey.tmp"), b"x").unwrap();
        let main = store.read_main().unwrap().unwrap();
        assert!(!store.after_unlock(&main).unwrap());
        assert!(!dir.file("kasa.vkey.tmp").exists());
        assert!(!dir.file("kasa.vkey.prev.tmp").exists());
        assert!(
            dir.file("kasa.vkey.prev").exists(),
            "aynı anahtarlar: korunur"
        );

        let (job, pending) = session
            .prepare_key_change(PW, PW, RecoveryChange::Disable, 3)
            .unwrap();
        store.write(&job).unwrap();
        session.commit(pending).unwrap();
        let main = store.read_main().unwrap().unwrap();
        assert!(dir.file("kasa.vkey.prev").exists());
        store.after_unlock(&main).unwrap();
        assert!(
            !dir.file("kasa.vkey.prev").exists(),
            "eski anahtarlı kopya silinir"
        );
    }

    #[test]
    fn candidates_are_restored_without_deleting_main() {
        let dir = TempDir::new();
        let store = Store::open(&dir.0).unwrap();
        let mut session = created(&store);
        let newest = save(&store, &mut session, 2);
        let (ahead, _) = session.prepare_save(vec![], 3).unwrap();
        fs::write(dir.file("kasa.vkey.tmp"), ahead.bytes()).unwrap();
        fs::write(dir.file("kasa.vkey"), b"bozuk").unwrap();

        let candidates = store.candidates();
        assert_eq!(
            candidates,
            [
                Candidate {
                    kind: CandidateKind::Tmp,
                    revision: 3
                },
                Candidate {
                    kind: CandidateKind::Prev,
                    revision: 1
                },
            ]
        );
        let bytes = store.read_candidate(CandidateKind::Tmp).unwrap();
        assert!(Session::open(&bytes, PW).is_ok());
        assert_eq!(
            store.restore_candidate(CandidateKind::Tmp, &[0; 32]),
            Err(StoreError::Changed)
        );
        store
            .restore_candidate(CandidateKind::Tmp, &file_digest(&bytes))
            .unwrap();
        assert_eq!(store.read_main().unwrap().unwrap(), ahead.bytes());
        assert_eq!(fs::read(dir.file("kasa.vkey.broken-1")).unwrap(), b"bozuk");
        // İkinci geri yükleme öncekini ezmez.
        fs::write(dir.file("kasa.vkey.tmp"), ahead.bytes()).unwrap();
        store
            .restore_candidate(CandidateKind::Tmp, &file_digest(&bytes))
            .unwrap();
        assert_eq!(fs::read(dir.file("kasa.vkey.broken-1")).unwrap(), b"bozuk");
        assert!(dir.file("kasa.vkey.broken-2").exists());
        assert!(!dir.file("kasa.vkey.tmp").exists());
        assert_ne!(newest, ahead.bytes());
    }

    #[test]
    fn header_is_read_without_whole_file() {
        let dir = TempDir::new();
        let store = Store::open(&dir.0).unwrap();
        assert_eq!(store.main_info(), Ok(None));
        let session = created(&store);
        let info = store.main_info().unwrap().unwrap().unwrap();
        assert_eq!((info.vault_id, info.revision), (*session.vault_id(), 1));
        // Gövdesi bozuk dosyanın başlığı yine okunur; karar tam çözmeye bırakılır.
        let mut bytes = fs::read(dir.file("kasa.vkey")).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        fs::write(dir.file("kasa.vkey"), &bytes).unwrap();
        assert!(store.main_info().unwrap().unwrap().is_ok());
    }

    #[test]
    fn oversized_file_is_rejected() {
        let dir = TempDir::new();
        let store = Store::open(&dir.0).unwrap();
        let file = File::create(dir.file("kasa.vkey")).unwrap();
        file.set_len(MAX_FILE_LEN as u64 + 1).unwrap();
        assert_eq!(store.read_main(), Err(StoreError::TooLarge));
    }
}
