//! Oturum, kilit ve otomatik kilit. Tasarım: `docs/PHASE3_DESIGN.md` "Oturum ve kilit".
//!
//! Kilit sırası: önce `kdf`, sonra `inner`; `store` içindeki yazma kilidi en sonda.
//! Dosya yazması `inner` tutulmadan yapılır ki kilitleme beklemesin.

use std::fmt;
use std::mem;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use vaultkey_core::{
    Entry, Error, PendingCommit, PendingRecovery, PendingVault, RecoveredVault, RecoveryChange,
    RecoveryKey, Session, WriteJob, create_vault, file_digest,
};
use zeroize::Zeroizing;

use crate::store::{Candidate, CandidateKind, Store, StoreError};

/// Arayüzden gelen parola ve anahtar dizeleri için üst sınır (bayt).
pub const MAX_INPUT: usize = 1024;
pub const DEFAULT_IDLE: Duration = Duration::from_secs(5 * 60);
pub const KEY_WRITE_WAIT: Duration = Duration::from_secs(10);
const CREATE_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const KEY_GROUPS: usize = 14;
const CHECKED_GROUPS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionError {
    Locked,
    Busy,
    WrongState,
    NoVault,
    VaultExists,
    NeedsRecovery,
    WrongGroups,
    InputTooLong,
    Core(Error),
    Store(StoreError),
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Locked => f.write_str("Kasa kilitli."),
            Self::Busy => f.write_str("Kasa şu anda kaydediliyor; biraz sonra tekrar dene."),
            Self::WrongState => f.write_str("Bu işlem şu anda yapılamaz."),
            Self::NoVault => f.write_str("Henüz bir kasa yok."),
            Self::VaultExists => f.write_str("Bu bilgisayarda zaten bir kasa var."),
            Self::NeedsRecovery => f.write_str("Kasa dosyası bozuk; kurtarma gerekiyor."),
            Self::WrongGroups => f.write_str("Yazılan gruplar kurtarma anahtarıyla eşleşmiyor."),
            Self::InputTooLong => f.write_str("Girdi çok uzun."),
            Self::Core(e) => e.fmt(f),
            Self::Store(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for SessionError {}

impl From<Error> for SessionError {
    fn from(e: Error) -> Self {
        Self::Core(e)
    }
}

impl From<StoreError> for SessionError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

/// Yeni anahtar yazan akış: kilitlenince mesaj buna göre seçilir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyFlow {
    Create,
    PasswordChange { new_recovery_key: bool },
    Recovery,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyOutcome {
    Saved,
    NotSaved,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    /// Kilitlendi; yeni anahtar yazılırken kilitlendiyse sonucu.
    Locked(Option<(KeyFlow, KeyOutcome)>),
    /// `Unknown` bildirilen yazma sonradan bitti.
    LateOutcome(KeyFlow, KeyOutcome),
}

pub type Notify = Box<dyn Fn(Notice) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    NoVault,
    NeedsRecovery(Vec<Candidate>),
    Locked,
    Creating,
    Unlocked(Info),
    Recovered,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Info {
    pub revision: u64,
    pub saved_at: u64,
    pub has_recovery: bool,
    pub newer_copy: bool,
}

/// Kullanıcıya bir kez gösterilecek anahtar ve sorulacak grup sıraları (0'dan).
pub struct ShownKey {
    pub display: Zeroizing<String>,
    pub groups: [usize; CHECKED_GROUPS],
}

impl fmt::Debug for ShownKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ShownKey(gizli)")
    }
}

#[derive(Clone, Copy)]
pub enum Secret<'a> {
    Password(&'a str),
    RecoveryKey(&'a str),
}

pub trait Clock: Send + Sync {
    fn monotonic(&self) -> Instant;
    /// Unix saniyesi.
    fn wall(&self) -> u64;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn monotonic(&self) -> Instant {
        Instant::now()
    }
    fn wall(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    }
}

#[derive(Clone, Copy)]
struct Stamp {
    mono: Instant,
    wall: u64,
}

impl Stamp {
    /// Tekdüze ve duvar saatinin büyüğü; duvar saati geri giderse sıfır sayılır.
    fn elapsed(&self, clock: &dyn Clock) -> Duration {
        let mono = clock.monotonic().saturating_duration_since(self.mono);
        let wall = Duration::from_secs(clock.wall().saturating_sub(self.wall));
        mono.max(wall)
    }
}

enum Commit {
    Create(PendingVault),
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "Aşama 4'te kayıt komutlarıyla bağlanır")
    )]
    Save(PendingCommit),
    Change(PendingCommit),
    Recovery(PendingRecovery),
}

/// Grup doğrulaması bekleyen, hazır yazma.
struct Verify {
    job: WriteJob,
    key: Option<RecoveryKey>,
    groups: [usize; CHECKED_GROUPS],
    commit: Commit,
    flow: KeyFlow,
}

enum State {
    Locked,
    Creating {
        verify: Option<Verify>,
        started: Stamp,
    },
    Unlocked {
        session: Session,
        verify: Option<Verify>,
    },
    Recovered {
        vault: RecoveredVault,
        verify: Option<Verify>,
    },
    /// Argon2 sürerken açık oturum geçici olarak `inner` dışında tutulur
    /// (`inner` kilitlenmeyi bekletmesin diye). `info`: `None` ise kurtarma oturumu.
    Preparing {
        info: Option<Info>,
    },
}

/// `Preparing` sırasında dışarı alınan oturum.
enum Held {
    Session(Session),
    Recovered(RecoveredVault),
}

/// Uçuştaki tek yazma. Kilitlenince `commit` düşürülür, işaret kalır.
struct Inflight {
    commit: Option<Commit>,
    flow: Option<KeyFlow>,
}

struct Inner {
    state: State,
    inflight: Option<Inflight>,
    last_active: Stamp,
    newer_copy: bool,
    main_corrupt: bool,
    /// Kilitlenmeden sonra biten anahtar yazmasının sonucu (kilit bunu okur).
    outcome: Option<(KeyFlow, KeyOutcome)>,
    /// Kilit `Unknown` bildirdi; yazma bitince ayrı olay gönderilir.
    late_wanted: bool,
}

enum Opened {
    Session(Session),
    Recovered(RecoveredVault),
}

pub struct Vault {
    store: Store,
    clock: Arc<dyn Clock>,
    idle: Duration,
    key_wait: Duration,
    notify: Notify,
    generation: AtomicU64,
    kdf: Mutex<()>,
    inner: Mutex<Inner>,
    written: Condvar,
}

impl Vault {
    pub fn new(store: Store, clock: Arc<dyn Clock>, idle: Duration, notify: Notify) -> Self {
        let now = Stamp {
            mono: clock.monotonic(),
            wall: clock.wall(),
        };
        Self {
            store,
            clock,
            idle,
            key_wait: KEY_WRITE_WAIT,
            notify,
            generation: AtomicU64::new(0),
            kdf: Mutex::new(()),
            inner: Mutex::new(Inner {
                state: State::Locked,
                inflight: None,
                last_active: now,
                newer_copy: false,
                main_corrupt: false,
                outcome: None,
                late_wanted: false,
            }),
            written: Condvar::new(),
        }
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn kdf(&self) -> MutexGuard<'_, ()> {
        self.kdf.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn stamp(&self) -> Stamp {
        Stamp {
            mono: self.clock.monotonic(),
            wall: self.clock.wall(),
        }
    }

    fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    pub fn status(&self) -> Status {
        let main_corrupt = {
            let inner = self.inner();
            match &inner.state {
                State::Locked => inner.main_corrupt,
                State::Creating { .. } => return Status::Creating,
                State::Recovered { .. } => return Status::Recovered,
                State::Unlocked { session, .. } => {
                    return Status::Unlocked(info_of(session, inner.newer_copy));
                }
                State::Preparing { info: Some(info) } => return Status::Unlocked(*info),
                State::Preparing { info: None } => return Status::Recovered,
            }
        };
        let candidates = self.store.candidates();
        let main = self.store.main_info();
        let broken = match &main {
            Ok(Some(info)) => main_corrupt || info.is_err(),
            Ok(None) | Err(StoreError::TooLarge) => true,
            Err(_) => false,
        };
        match (broken, candidates.is_empty()) {
            (true, false) => Status::NeedsRecovery(candidates),
            (true, true) if matches!(main, Ok(None)) => Status::NoVault,
            _ => Status::Locked,
        }
    }

    /// Kilitli ve uçuşta yazma yokken `Ok`.
    fn ensure_idle_locked(&self) -> Result<(), SessionError> {
        let inner = self.inner();
        if inner.inflight.is_some() {
            return Err(SessionError::Busy);
        }
        match inner.state {
            State::Locked => Ok(()),
            _ => Err(SessionError::WrongState),
        }
    }

    /// Uzun bir işlemin sonucunu yalnızca arada kilitlenmediyse uygular.
    fn enter(&self, generation: u64, opened: Opened, newer: bool) -> Result<(), SessionError> {
        let mut inner = self.inner();
        if self.generation() != generation || !matches!(inner.state, State::Locked) {
            return Err(SessionError::Locked);
        }
        inner.state = match opened {
            Opened::Session(session) => State::Unlocked {
                session,
                verify: None,
            },
            Opened::Recovered(vault) => State::Recovered {
                vault,
                verify: None,
            },
        };
        inner.newer_copy = newer;
        inner.main_corrupt = false;
        inner.late_wanted = false;
        inner.last_active = self.stamp();
        Ok(())
    }

    fn open(secret: Secret<'_>, bytes: &[u8]) -> Result<Opened, SessionError> {
        match secret {
            Secret::Password(password) => Ok(Opened::Session(Session::open(bytes, password)?)),
            Secret::RecoveryKey(key) => {
                let key = RecoveryKey::parse(key)?;
                Ok(Opened::Recovered(Session::open_with_recovery(bytes, &key)?))
            }
        }
    }

    pub fn unlock(&self, secret: Secret<'_>) -> Result<(), SessionError> {
        check_secret(secret)?;
        let _kdf = self.kdf();
        self.ensure_idle_locked()?;
        let generation = self.generation();
        let Some(bytes) = self.store.read_main()? else {
            return Err(if self.store.candidates().is_empty() {
                SessionError::NoVault
            } else {
                SessionError::NeedsRecovery
            });
        };
        let opened = match Self::open(secret, &bytes) {
            Ok(opened) => opened,
            Err(SessionError::Core(Error::Corrupt)) if !self.store.candidates().is_empty() => {
                self.inner().main_corrupt = true;
                return Err(SessionError::NeedsRecovery);
            }
            Err(e) => return Err(e),
        };
        let newer = self.store.after_unlock(&bytes).unwrap_or(false);
        self.enter(generation, opened, newer)
    }

    /// Asıl dosya yok veya bozukken bir yedek kopyayı geri getirir.
    /// Asıl dosya aynı sırla açılıyorsa o kullanılır; yanlış sır adaya geçmez.
    pub fn recover_candidate(
        &self,
        kind: CandidateKind,
        secret: Secret<'_>,
    ) -> Result<(), SessionError> {
        check_secret(secret)?;
        let _kdf = self.kdf();
        self.ensure_idle_locked()?;
        let generation = self.generation();
        match self.store.read_main() {
            Ok(Some(bytes)) => match Self::open(secret, &bytes) {
                Ok(opened) => {
                    let newer = self.store.after_unlock(&bytes).unwrap_or(false);
                    return self.enter(generation, opened, newer);
                }
                Err(SessionError::Core(Error::Corrupt)) => {}
                Err(e) => return Err(e),
            },
            Ok(None) | Err(StoreError::TooLarge) => {}
            Err(e) => return Err(e.into()),
        }
        let bytes = self.store.read_candidate(kind)?;
        let opened = Self::open(secret, &bytes)?;
        self.store.restore_candidate(kind, &file_digest(&bytes))?;
        let newer = self.store.after_unlock(&bytes).unwrap_or(false);
        self.enter(generation, opened, newer)
    }

    pub fn create_begin(
        &self,
        password: &str,
        with_recovery: bool,
    ) -> Result<Option<ShownKey>, SessionError> {
        check_input(password)?;
        let _kdf = self.kdf();
        self.ensure_idle_locked()?;
        if self.store.read_main()?.is_some() || !self.store.candidates().is_empty() {
            return Err(SessionError::VaultExists);
        }
        let generation = self.generation();
        let key = with_recovery.then(RecoveryKey::generate).transpose()?;
        let (job, pending) = create_vault(password, key.as_ref(), self.clock.wall())?;
        let groups = pick_groups()?;
        let shown = key.as_ref().map(|k| ShownKey {
            display: k.to_display(),
            groups,
        });
        let mut inner = self.inner();
        if self.generation() != generation || !matches!(inner.state, State::Locked) {
            return Err(SessionError::Locked);
        }
        inner.state = State::Creating {
            verify: Some(Verify {
                job,
                key,
                groups,
                commit: Commit::Create(pending),
                flow: KeyFlow::Create,
            }),
            started: self.stamp(),
        };
        inner.late_wanted = false;
        Ok(shown)
    }

    pub fn create_cancel(&self) {
        let mut inner = self.inner();
        if matches!(
            inner.state,
            State::Creating {
                verify: Some(_),
                ..
            }
        ) {
            inner.state = State::Locked;
        }
    }

    pub fn change_password_begin(
        &self,
        current: &str,
        new: &str,
        new_recovery_key: bool,
    ) -> Result<Option<ShownKey>, SessionError> {
        check_input(current)?;
        check_input(new)?;
        let _kdf = self.kdf();
        let (held, generation) = self.take_for_prepare(false)?;
        let prepared = match &held {
            Held::Session(session) => self.prepare_change(session, current, new, new_recovery_key),
            Held::Recovered(_) => Err(SessionError::WrongState),
        };
        match prepared {
            Ok((verify, shown)) => self
                .put_back(generation, held, Some(verify))
                .map(|()| shown),
            Err(e) => self.put_back(generation, held, None).and(Err(e)),
        }
    }

    fn prepare_change(
        &self,
        session: &Session,
        current: &str,
        new: &str,
        new_recovery_key: bool,
    ) -> Result<(Verify, Option<ShownKey>), SessionError> {
        let key = new_recovery_key.then(RecoveryKey::generate).transpose()?;
        let change = key
            .as_ref()
            .map_or(RecoveryChange::Disable, RecoveryChange::Replace);
        let (job, pending) = session.prepare_key_change(current, new, change, self.clock.wall())?;
        let groups = pick_groups()?;
        let shown = key.as_ref().map(|k| ShownKey {
            display: k.to_display(),
            groups,
        });
        let verify = Verify {
            job,
            key,
            groups,
            commit: Commit::Change(pending),
            flow: KeyFlow::PasswordChange { new_recovery_key },
        };
        Ok((verify, shown))
    }

    /// Açık oturumu Argon2 süresince `inner` dışına alır; durum `Preparing` olur.
    fn take_for_prepare(&self, recovered: bool) -> Result<(Held, u64), SessionError> {
        let mut inner = self.inner();
        if inner.inflight.is_some() {
            return Err(SessionError::Busy);
        }
        let newer = inner.newer_copy;
        let held = match mem::replace(&mut inner.state, State::Preparing { info: None }) {
            State::Unlocked { session, .. } if !recovered => {
                inner.state = State::Preparing {
                    info: Some(info_of(&session, newer)),
                };
                Held::Session(session)
            }
            State::Recovered { vault, .. } if recovered => Held::Recovered(vault),
            other => {
                let error = locked_or_wrong(&other);
                inner.state = other;
                return Err(error);
            }
        };
        Ok((held, self.generation()))
    }

    /// Hazırlanan oturumu geri koyar; arada kilitlendiyse oturum düşürülür.
    fn put_back(
        &self,
        generation: u64,
        held: Held,
        verify: Option<Verify>,
    ) -> Result<(), SessionError> {
        let mut inner = self.inner();
        if self.generation() != generation || !matches!(inner.state, State::Preparing { .. }) {
            return Err(SessionError::Locked);
        }
        inner.state = match held {
            Held::Session(session) => State::Unlocked { session, verify },
            Held::Recovered(vault) => State::Recovered { vault, verify },
        };
        inner.last_active = self.stamp();
        Ok(())
    }

    /// Kurtarma anahtarıyla açılmış kasada zorunlu yeni parola ve yeni anahtar.
    pub fn recovery_rekey_begin(&self, new: &str) -> Result<ShownKey, SessionError> {
        check_input(new)?;
        let _kdf = self.kdf();
        let (held, generation) = self.take_for_prepare(true)?;
        let prepared = match &held {
            Held::Recovered(vault) => self.prepare_rekey(vault, new),
            Held::Session(_) => Err(SessionError::WrongState),
        };
        match prepared {
            Ok((verify, shown)) => self
                .put_back(generation, held, Some(verify))
                .map(|()| shown),
            Err(e) => self.put_back(generation, held, None).and(Err(e)),
        }
    }

    fn prepare_rekey(
        &self,
        vault: &RecoveredVault,
        new: &str,
    ) -> Result<(Verify, ShownKey), SessionError> {
        let key = RecoveryKey::generate()?;
        let (job, pending) = vault.prepare_key_change(new, &key, self.clock.wall())?;
        let groups = pick_groups()?;
        let shown = ShownKey {
            display: key.to_display(),
            groups,
        };
        let verify = Verify {
            job,
            key: Some(key),
            groups,
            commit: Commit::Recovery(pending),
            flow: KeyFlow::Recovery,
        };
        Ok((verify, shown))
    }

    /// Grupları denetler, yazar ve uygular. `true`: eski anahtarlı `.prev` kopyası kalmadı.
    pub fn verify(&self, answers: &[&str]) -> Result<bool, SessionError> {
        let (job, generation) = self.start_verified_write(answers)?;
        let written = self.store.write(&job);
        drop(job);
        self.finish(generation, written)
    }

    fn start_verified_write(&self, answers: &[&str]) -> Result<(WriteJob, u64), SessionError> {
        if answers.iter().any(|a| a.len() > MAX_INPUT) {
            return Err(SessionError::InputTooLong);
        }
        let mut inner = self.inner();
        if inner.inflight.is_some() {
            return Err(SessionError::Busy);
        }
        let slot = match &mut inner.state {
            State::Creating { verify, .. }
            | State::Unlocked { verify, .. }
            | State::Recovered { verify, .. } => verify,
            State::Locked => return Err(SessionError::Locked),
            State::Preparing { .. } => return Err(SessionError::WrongState),
        };
        let pending = slot.take().ok_or(SessionError::WrongState)?;
        if let Some(key) = &pending.key
            && !groups_match(key, &pending.groups, answers)
        {
            *slot = Some(pending);
            return Err(SessionError::WrongGroups);
        }
        let Verify {
            job, commit, flow, ..
        } = pending;
        inner.inflight = Some(Inflight {
            commit: Some(commit),
            flow: Some(flow),
        });
        inner.last_active = self.stamp();
        Ok((job, self.generation()))
    }

    /// Kayıtların şifreli halini yazar. Uçuşta başka yazma varsa reddedilir.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "Aşama 4'te kayıt komutlarıyla bağlanır")
    )]
    pub fn save(&self, entries: Vec<Entry>) -> Result<(), SessionError> {
        let (job, generation) = self.start_save(entries)?;
        let written = self.store.write(&job);
        drop(job);
        self.finish(generation, written).map(drop)
    }

    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "Aşama 4'te kayıt komutlarıyla bağlanır")
    )]
    fn start_save(&self, entries: Vec<Entry>) -> Result<(WriteJob, u64), SessionError> {
        let mut inner = self.inner();
        if inner.inflight.is_some() {
            return Err(SessionError::Busy);
        }
        let now = self.clock.wall();
        let State::Unlocked { session, .. } = &inner.state else {
            return Err(locked_or_wrong(&inner.state));
        };
        let (job, pending) = session.prepare_save(entries, now)?;
        inner.inflight = Some(Inflight {
            commit: Some(Commit::Save(pending)),
            flow: None,
        });
        inner.last_active = self.stamp();
        Ok((job, self.generation()))
    }

    fn finish(
        &self,
        generation: u64,
        written: Result<(), StoreError>,
    ) -> Result<bool, SessionError> {
        let mut late = None;
        let result = {
            let mut inner = self.inner();
            let inflight = inner.inflight.take();
            self.written.notify_all();
            let current = self.generation() == generation;
            match (inflight, written) {
                (
                    Some(Inflight {
                        commit: Some(commit),
                        ..
                    }),
                    written,
                ) if current => match written {
                    Ok(()) => self.apply(&mut inner, commit),
                    Err(e) => {
                        if matches!(commit, Commit::Create(_)) {
                            inner.state = State::Locked;
                        }
                        Err(e.into())
                    }
                },
                (
                    Some(Inflight {
                        flow: Some(flow), ..
                    }),
                    written,
                ) => {
                    let outcome = if written.is_ok() {
                        KeyOutcome::Saved
                    } else {
                        KeyOutcome::NotSaved
                    };
                    if mem::take(&mut inner.late_wanted) {
                        late = Some(Notice::LateOutcome(flow, outcome));
                    } else {
                        inner.outcome = Some((flow, outcome));
                    }
                    Err(SessionError::Locked)
                }
                _ => Err(SessionError::Locked),
            }
        };
        if let Some(notice) = late {
            (self.notify)(notice);
        }
        result
    }

    fn apply(&self, inner: &mut Inner, commit: Commit) -> Result<bool, SessionError> {
        match commit {
            Commit::Create(pending) => {
                inner.state = State::Unlocked {
                    session: pending.commit(),
                    verify: None,
                };
                Ok(true)
            }
            Commit::Save(pending) => {
                unlocked_session(inner)?.commit(pending)?;
                Ok(false)
            }
            Commit::Change(pending) => {
                unlocked_session(inner)?.commit(pending)?;
                Ok(self.store.remove_prev().is_ok())
            }
            Commit::Recovery(pending) => match mem::replace(&mut inner.state, State::Locked) {
                State::Recovered { vault, .. } => {
                    inner.state = State::Unlocked {
                        session: vault.commit(pending)?,
                        verify: None,
                    };
                    Ok(self.store.remove_prev().is_ok())
                }
                other => {
                    inner.state = other;
                    Err(SessionError::WrongState)
                }
            },
        }
    }

    /// Hemen kilitler. Yeni anahtar yazılıyorsa sonucu en çok `key_wait` bekler.
    /// Gösterilmiş ama yazılmamış bir anahtar düşürülürse `NotSaved` bildirilir.
    pub fn lock(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        let notice = {
            let mut inner = self.inner();
            let was_locked = matches!(inner.state, State::Locked);
            let dropped = match &inner.state {
                State::Creating {
                    verify: Some(v), ..
                }
                | State::Unlocked {
                    verify: Some(v), ..
                }
                | State::Recovered {
                    verify: Some(v), ..
                } if v.key.is_some() => Some((v.flow, KeyOutcome::NotSaved)),
                _ => None,
            };
            inner.state = State::Locked;
            inner.newer_copy = false;
            let waiting = inner.inflight.as_mut().and_then(|f| {
                f.commit = None;
                f.flow
            });
            if waiting.is_some() {
                inner = self
                    .written
                    .wait_timeout_while(inner, self.key_wait, |i| i.inflight.is_some())
                    .map_or_else(|e| e.into_inner().0, |(guard, _)| guard);
            }
            let notice = match (inner.outcome.take(), waiting) {
                (Some(outcome), _) => Some(outcome),
                (None, Some(flow)) if inner.inflight.is_some() => {
                    inner.late_wanted = true;
                    Some((flow, KeyOutcome::Unknown))
                }
                _ => dropped,
            };
            // Zaten kilitliyken ikinci bildirim, önceki sonuç mesajını ezmesin.
            if was_locked && notice.is_none() {
                return;
            }
            notice
        };
        (self.notify)(Notice::Locked(notice));
    }

    /// Kullanıcı etkinliği. Kalan süreyi döndürür.
    pub fn touch(&self) -> Result<Duration, SessionError> {
        let mut inner = self.inner();
        match inner.state {
            State::Locked => Err(SessionError::Locked),
            State::Creating { .. } => Ok(self.idle),
            State::Unlocked { .. } | State::Recovered { .. } | State::Preparing { .. } => {
                inner.last_active = self.stamp();
                Ok(self.idle)
            }
        }
    }

    /// Zamanlayıcıdan saniyede bir çağrılır. Süre dolduysa kilitler.
    pub fn tick(&self) -> Option<Duration> {
        let remaining = {
            let inner = self.inner();
            let (since, limit) = match &inner.state {
                State::Locked => return None,
                State::Creating { started, .. } => (*started, CREATE_TIMEOUT),
                State::Unlocked { .. } | State::Recovered { .. } | State::Preparing { .. } => {
                    (inner.last_active, self.idle)
                }
            };
            limit.saturating_sub(since.elapsed(&*self.clock))
        };
        if remaining.is_zero() {
            self.lock();
            None
        } else {
            Some(remaining)
        }
    }
}

fn info_of(session: &Session, newer_copy: bool) -> Info {
    Info {
        revision: session.revision(),
        saved_at: session.saved_at(),
        has_recovery: session.has_recovery(),
        newer_copy,
    }
}

fn locked_or_wrong(state: &State) -> SessionError {
    match state {
        State::Locked => SessionError::Locked,
        _ => SessionError::WrongState,
    }
}

fn unlocked_session(inner: &mut Inner) -> Result<&mut Session, SessionError> {
    match &mut inner.state {
        State::Unlocked { session, .. } => Ok(session),
        state => Err(locked_or_wrong(state)),
    }
}

fn check_input(text: &str) -> Result<(), SessionError> {
    if text.len() > MAX_INPUT {
        Err(SessionError::InputTooLong)
    } else {
        Ok(())
    }
}

fn check_secret(secret: Secret<'_>) -> Result<(), SessionError> {
    match secret {
        Secret::Password(text) | Secret::RecoveryKey(text) => check_input(text),
    }
}

/// 14 gruptan farklı 3 tanesi, sıralı.
fn pick_groups() -> Result<[usize; CHECKED_GROUPS], SessionError> {
    let mut out = [0usize; CHECKED_GROUPS];
    let mut count = 0;
    while count < CHECKED_GROUPS {
        let mut byte = [0u8; 1];
        getrandom::fill(&mut byte).map_err(|_| Error::RandomUnavailable)?;
        let value = usize::from(byte[0]);
        // Modülo sapmasını önlemek için 14'ün katının üstü atılır.
        if value >= 256 - 256 % KEY_GROUPS {
            continue;
        }
        let group = value % KEY_GROUPS;
        if !out[..count].contains(&group) {
            out[count] = group;
            count += 1;
        }
    }
    out.sort_unstable();
    Ok(out)
}

fn groups_match(key: &RecoveryKey, groups: &[usize; CHECKED_GROUPS], answers: &[&str]) -> bool {
    if answers.len() != CHECKED_GROUPS {
        return false;
    }
    let display = key.to_display();
    let parts: Vec<&str> = display.split('-').collect();
    groups.iter().zip(answers).all(|(&group, answer)| {
        let typed: Zeroizing<String> = Zeroizing::new(
            answer
                .chars()
                .filter(|c| !c.is_whitespace())
                .map(|c| match c {
                    'ı' | 'İ' => 'I',
                    other => other.to_ascii_uppercase(),
                })
                .collect(),
        );
        parts.get(group).is_some_and(|part| *part == typed.as_str())
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::thread;
    use vaultkey_core::new_entry_id;

    const PW: &str = "mavi kedi uzun yol";
    const PW2: &str = "yeşil masa kısa gün";

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let dir =
                std::env::temp_dir().join(format!("vaultkey-session-{}", new_entry_id().unwrap()));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    struct FakeClock(Mutex<(Instant, u64)>);

    impl FakeClock {
        fn advance(&self, mono: u64, wall: i64) {
            let mut t = self.0.lock().unwrap();
            t.0 += Duration::from_secs(mono);
            t.1 = t.1.saturating_add_signed(wall);
        }
    }

    impl Clock for FakeClock {
        fn monotonic(&self) -> Instant {
            self.0.lock().unwrap().0
        }
        fn wall(&self) -> u64 {
            self.0.lock().unwrap().1
        }
    }

    struct Fixture {
        vault: Arc<Vault>,
        clock: Arc<FakeClock>,
        notices: Arc<Mutex<Vec<Notice>>>,
        dir: TempDir,
    }

    fn fixture() -> Fixture {
        let dir = TempDir::new();
        let clock = Arc::new(FakeClock(Mutex::new((Instant::now(), 1_000_000))));
        let notices = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&notices);
        let mut vault = Vault::new(
            Store::open(&dir.0).unwrap(),
            clock.clone(),
            DEFAULT_IDLE,
            Box::new(move |n| sink.lock().unwrap().push(n)),
        );
        vault.key_wait = Duration::from_millis(300);
        Fixture {
            vault: Arc::new(vault),
            clock,
            notices,
            dir,
        }
    }

    fn answers(shown: &ShownKey) -> Vec<String> {
        let parts: Vec<&str> = shown.display.split('-').collect();
        shown
            .groups
            .iter()
            .map(|&g| parts[g].to_lowercase())
            .collect()
    }

    fn verify_with(vault: &Vault, shown: &ShownKey) -> Result<bool, SessionError> {
        let a = answers(shown);
        vault.verify(&a.iter().map(String::as_str).collect::<Vec<_>>())
    }

    /// Kurtarmalı kasa oluşturur, açık bırakır; anahtarın görünen halini döndürür.
    fn created(f: &Fixture) -> Zeroizing<String> {
        assert_eq!(f.vault.status(), Status::NoVault);
        let shown = f.vault.create_begin(PW, true).unwrap().unwrap();
        assert_eq!(f.vault.status(), Status::Creating);
        verify_with(&f.vault, &shown).unwrap();
        shown.display
    }

    fn last_notice(f: &Fixture) -> Notice {
        *f.notices.lock().unwrap().last().unwrap()
    }

    #[test]
    fn create_requires_matching_groups() {
        let f = fixture();
        let shown = f.vault.create_begin(PW, true).unwrap().unwrap();
        assert_eq!(
            f.vault.verify(&["AAAA", "AAAA", "AAAA"]),
            Err(SessionError::WrongGroups)
        );
        assert_eq!(f.vault.verify(&["AAAA"]), Err(SessionError::WrongGroups));
        assert!(!f.dir.0.join("kasa.vkey").exists());
        verify_with(&f.vault, &shown).unwrap();
        assert!(matches!(
            f.vault.status(),
            Status::Unlocked(Info {
                has_recovery: true,
                ..
            })
        ));
        assert_eq!(
            f.vault.create_begin(PW, false).err(),
            Some(SessionError::WrongState)
        );
    }

    #[test]
    fn create_cancel_and_timeout_leave_no_vault() {
        let f = fixture();
        f.vault.create_begin(PW, false).unwrap();
        f.vault.create_cancel();
        assert_eq!(f.vault.status(), Status::NoVault);
        f.vault.create_begin(PW, true).unwrap();
        f.clock.advance(14 * 60, 14 * 60);
        assert!(f.vault.tick().is_some());
        f.clock.advance(60, 60);
        assert_eq!(f.vault.tick(), None);
        assert_eq!(f.vault.status(), Status::NoVault);
    }

    #[test]
    fn auto_lock_uses_both_clocks() {
        let f = fixture();
        created(&f);
        // Tekdüze saat.
        f.clock.advance(299, 0);
        assert_eq!(f.vault.tick(), Some(Duration::from_secs(1)));
        f.clock.advance(1, 0);
        assert_eq!(f.vault.tick(), None);
        assert_eq!(f.vault.status(), Status::Locked);
        assert_eq!(last_notice(&f), Notice::Locked(None));
        assert_eq!(f.vault.touch(), Err(SessionError::Locked));

        // Uyku: yalnız duvar saati ilerler.
        f.vault.unlock(Secret::Password(PW)).unwrap();
        f.clock.advance(0, 301);
        assert_eq!(f.vault.tick(), None);

        // Duvar saati geri alınır: sıfır sayılır, tekdüze saat yine kilitler.
        f.vault.unlock(Secret::Password(PW)).unwrap();
        f.clock.advance(0, -3600);
        f.clock.advance(200, 0);
        assert!(f.vault.tick().is_some());
        f.vault.touch().unwrap();
        f.clock.advance(299, 0);
        assert!(f.vault.tick().is_some());
        f.clock.advance(1, 0);
        assert_eq!(f.vault.tick(), None);
    }

    #[test]
    fn stale_unlock_result_is_discarded() {
        let f = fixture();
        created(&f);
        f.vault.lock();
        let generation = f.vault.generation();
        let bytes = f.vault.store.read_main().unwrap().unwrap();
        let opened = Vault::open(Secret::Password(PW), &bytes).unwrap();
        f.vault.lock();
        assert_eq!(
            f.vault.enter(generation, opened, false),
            Err(SessionError::Locked)
        );
        assert_eq!(f.vault.status(), Status::Locked);
    }

    #[test]
    fn parallel_unlock_opens_once() {
        let f = fixture();
        created(&f);
        f.vault.lock();
        let threads: Vec<_> = (0..2)
            .map(|_| {
                let vault = Arc::clone(&f.vault);
                thread::spawn(move || vault.unlock(Secret::Password(PW)))
            })
            .collect();
        let mut results: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
        results.sort_by_key(Result::is_err);
        assert_eq!(results, [Ok(()), Err(SessionError::WrongState)]);
    }

    #[test]
    fn second_write_is_rejected_while_first_is_in_flight() {
        let f = fixture();
        created(&f);
        let (job, generation) = f.vault.start_save(vec![]).unwrap();
        assert_eq!(f.vault.save(vec![]), Err(SessionError::Busy));
        assert_eq!(
            f.vault.change_password_begin(PW, PW2, false).err(),
            Some(SessionError::Busy)
        );
        let written = f.vault.store.write(&job);
        f.vault.finish(generation, written).unwrap();
        f.vault.save(vec![]).unwrap();
        assert!(matches!(
            f.vault.status(),
            Status::Unlocked(Info { revision: 3, .. })
        ));
    }

    fn lock_during_key_write(f: &Fixture, write_succeeds: bool) -> Notice {
        created(f);
        f.vault.change_password_begin(PW, PW2, false).unwrap();
        let (job, generation) = f.vault.start_verified_write(&[]).unwrap();
        let locker = {
            let vault = Arc::clone(&f.vault);
            thread::spawn(move || vault.lock())
        };
        while f.vault.generation() == generation {
            thread::yield_now();
        }
        let written = if write_succeeds {
            f.vault.store.write(&job)
        } else {
            Err(StoreError::Io)
        };
        assert_eq!(
            f.vault.finish(generation, written),
            Err(SessionError::Locked)
        );
        locker.join().unwrap();
        last_notice(f)
    }

    #[test]
    fn lock_during_key_change_reports_saved() {
        let f = fixture();
        let flow = KeyFlow::PasswordChange {
            new_recovery_key: false,
        };
        assert_eq!(
            lock_during_key_write(&f, true),
            Notice::Locked(Some((flow, KeyOutcome::Saved)))
        );
        assert_eq!(
            f.vault.unlock(Secret::Password(PW)),
            Err(SessionError::Core(Error::WrongKeyOrCorrupt))
        );
        f.vault.unlock(Secret::Password(PW2)).unwrap();
    }

    #[test]
    fn lock_during_key_change_reports_not_saved() {
        let f = fixture();
        let flow = KeyFlow::PasswordChange {
            new_recovery_key: false,
        };
        assert_eq!(
            lock_during_key_write(&f, false),
            Notice::Locked(Some((flow, KeyOutcome::NotSaved)))
        );
        f.vault.unlock(Secret::Password(PW)).unwrap();
    }

    #[test]
    fn slow_key_write_reports_unknown_then_late_outcome() {
        let f = fixture();
        created(&f);
        f.vault.change_password_begin(PW, PW2, false).unwrap();
        let (job, generation) = f.vault.start_verified_write(&[]).unwrap();
        f.vault.lock();
        let flow = KeyFlow::PasswordChange {
            new_recovery_key: false,
        };
        assert_eq!(
            last_notice(&f),
            Notice::Locked(Some((flow, KeyOutcome::Unknown)))
        );
        assert_eq!(
            f.vault.unlock(Secret::Password(PW)),
            Err(SessionError::Busy)
        );
        let written = f.vault.store.write(&job);
        assert_eq!(
            f.vault.finish(generation, written),
            Err(SessionError::Locked)
        );
        assert_eq!(
            last_notice(&f),
            Notice::LateOutcome(flow, KeyOutcome::Saved)
        );
        f.vault.unlock(Secret::Password(PW2)).unwrap();
    }

    #[test]
    fn recovery_forces_new_password_and_key() {
        let f = fixture();
        let old_key = created(&f);
        f.vault.lock();
        f.vault.unlock(Secret::RecoveryKey(&old_key)).unwrap();
        assert_eq!(f.vault.status(), Status::Recovered);
        assert_eq!(f.vault.save(vec![]), Err(SessionError::WrongState));
        let shown = f.vault.recovery_rekey_begin(PW2).unwrap();
        assert!(verify_with(&f.vault, &shown).unwrap());
        assert!(matches!(f.vault.status(), Status::Unlocked(_)));
        f.vault.lock();
        assert!(f.vault.unlock(Secret::RecoveryKey(&old_key)).is_err());
        assert!(f.vault.unlock(Secret::Password(PW)).is_err());
        f.vault.unlock(Secret::RecoveryKey(&shown.display)).unwrap();
    }

    #[test]
    fn password_change_removes_old_copy() {
        let f = fixture();
        created(&f);
        f.vault.save(vec![]).unwrap();
        assert!(f.dir.0.join("kasa.vkey.prev").exists());
        let shown = f
            .vault
            .change_password_begin(PW, PW2, true)
            .unwrap()
            .unwrap();
        assert!(verify_with(&f.vault, &shown).unwrap());
        assert!(!f.dir.0.join("kasa.vkey.prev").exists());
        assert_eq!(
            f.vault.change_password_begin(PW, PW2, false).err(),
            Some(SessionError::Core(Error::WrongKeyOrCorrupt))
        );
    }

    #[test]
    fn corrupt_main_offers_candidates_but_wrong_password_does_not() {
        let f = fixture();
        created(&f);
        f.vault.save(vec![]).unwrap();
        f.vault.lock();
        let main = f.dir.0.join("kasa.vkey");
        let good = fs::read(&main).unwrap();

        // Yanlış parola: aday sunulmaz, asıl dosyaya dokunulmaz.
        assert_eq!(
            f.vault
                .recover_candidate(CandidateKind::Prev, Secret::Password(PW2)),
            Err(SessionError::Core(Error::WrongKeyOrCorrupt))
        );
        assert_eq!(fs::read(&main).unwrap(), good);
        assert_eq!(f.vault.status(), Status::Locked);

        // Gövde bozuk: kurtarma önerilir.
        let mut broken = good.clone();
        let last = broken.len() - 1;
        broken[last] ^= 1;
        fs::write(&main, &broken).unwrap();
        assert_eq!(
            f.vault.unlock(Secret::Password(PW)),
            Err(SessionError::NeedsRecovery)
        );
        assert!(matches!(f.vault.status(), Status::NeedsRecovery(c) if c.len() == 1));
        f.vault
            .recover_candidate(CandidateKind::Prev, Secret::Password(PW))
            .unwrap();
        assert!(matches!(
            f.vault.status(),
            Status::Unlocked(Info { revision: 1, .. })
        ));
        assert_eq!(
            fs::read(f.dir.0.join("kasa.vkey.broken-1")).unwrap(),
            broken
        );
    }

    #[test]
    fn oversized_input_is_rejected() {
        let f = fixture();
        let long = "a".repeat(MAX_INPUT + 1);
        assert_eq!(
            f.vault.create_begin(&long, false).err(),
            Some(SessionError::InputTooLong)
        );
        assert_eq!(
            f.vault.unlock(Secret::RecoveryKey(&long)),
            Err(SessionError::InputTooLong)
        );
        assert_eq!(f.vault.verify(&[&long]), Err(SessionError::InputTooLong));
    }

    #[test]
    fn lock_with_shown_but_unsaved_key_reports_not_saved() {
        let f = fixture();
        f.vault.create_begin(PW, true).unwrap();
        f.vault.lock();
        assert_eq!(
            last_notice(&f),
            Notice::Locked(Some((KeyFlow::Create, KeyOutcome::NotSaved)))
        );
        // İkinci kilit önceki mesajı ezmez.
        let count = f.notices.lock().unwrap().len();
        f.vault.lock();
        assert_eq!(f.notices.lock().unwrap().len(), count);

        // Oluşturmada 15 dakika zaman aşımı da aynı mesajı verir.
        f.vault.create_begin(PW, true).unwrap();
        f.clock.advance(15 * 60, 15 * 60);
        assert_eq!(f.vault.tick(), None);
        assert_eq!(
            last_notice(&f),
            Notice::Locked(Some((KeyFlow::Create, KeyOutcome::NotSaved)))
        );

        created(&f);
        f.vault.change_password_begin(PW, PW2, true).unwrap();
        f.vault.lock();
        let flow = KeyFlow::PasswordChange {
            new_recovery_key: true,
        };
        assert_eq!(
            last_notice(&f),
            Notice::Locked(Some((flow, KeyOutcome::NotSaved)))
        );
        f.vault.unlock(Secret::Password(PW)).unwrap();
    }

    #[test]
    fn lock_while_preparing_drops_session_without_waiting() {
        let f = fixture();
        created(&f);
        let (held, generation) = f.vault.take_for_prepare(false).unwrap();
        assert!(matches!(f.vault.status(), Status::Unlocked(_)));
        assert_eq!(f.vault.touch(), Ok(DEFAULT_IDLE));
        assert_eq!(f.vault.save(vec![]), Err(SessionError::WrongState));
        // `inner` serbest: kilit Argon2'yi beklemeden tamamlanır.
        f.vault.lock();
        assert_eq!(f.vault.status(), Status::Locked);
        assert_eq!(
            f.vault.put_back(generation, held, None),
            Err(SessionError::Locked)
        );
        assert_eq!(f.vault.status(), Status::Locked);
    }

    #[test]
    fn groups_are_distinct_and_in_range() {
        for _ in 0..200 {
            let g = pick_groups().unwrap();
            assert!(g[0] < g[1] && g[1] < g[2] && g[2] < KEY_GROUPS);
        }
    }
}
