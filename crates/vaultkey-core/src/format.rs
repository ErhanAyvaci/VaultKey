//! Kasa dosyası biçimi v1. Bayt düzeni: `docs/ARCHITECTURE.md`.

use crate::Error;
use crate::crypto::{KdfParams, NONCE_LEN, SALT_LEN, TAG_LEN};

pub const MAX_FILE_LEN: usize = 64 * 1024 * 1024;
/// Kurtarma yuvası sonradan eklenebilsin diye her zaman iki yuvaya göre.
pub const MAX_PLAINTEXT_LEN: usize = MAX_FILE_LEN - HEADER_LEN - 2 * SLOT_LEN - NONCE_LEN - TAG_LEN;

const MAGIC: &[u8; 8] = b"VAULTKEY";
const VERSION: u16 = 1;
const HEADER_LEN: usize = 36;
const SLOT_LEN: usize = 104;
const SLOT_META_LEN: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotKind {
    Password(KdfParams),
    Recovery,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    pub kind: SlotKind,
    pub salt: [u8; SALT_LEN],
    pub nonce: [u8; NONCE_LEN],
    pub wrapped: [u8; 32 + TAG_LEN],
}

impl Slot {
    fn to_bytes(self) -> [u8; SLOT_LEN] {
        let mut out = [0u8; SLOT_LEN];
        match self.kind {
            SlotKind::Password(kdf) => {
                out[0] = 1;
                out[1] = 1;
                out[4..8].copy_from_slice(&kdf.m_kib.to_le_bytes());
                out[8..12].copy_from_slice(&kdf.t.to_le_bytes());
                out[12..16].copy_from_slice(&kdf.p.to_le_bytes());
            }
            SlotKind::Recovery => {
                out[0] = 2;
                out[1] = 2;
            }
        }
        out[16..32].copy_from_slice(&self.salt);
        out[32..56].copy_from_slice(&self.nonce);
        out[56..].copy_from_slice(&self.wrapped);
        out
    }

    fn parse(bytes: &[u8]) -> Result<Self, Error> {
        let mut r = Reader(bytes);
        let [kind, kdf, reserved_a, reserved_b] = r.take()?;
        let params = KdfParams {
            m_kib: u32::from_le_bytes(r.take()?),
            t: u32::from_le_bytes(r.take()?),
            p: u32::from_le_bytes(r.take()?),
        };
        let kind = match (kind, kdf, reserved_a, reserved_b) {
            (1, 1, 0, 0) => SlotKind::Password(params.check()?),
            (2, 2, 0, 0) if (params.m_kib, params.t, params.p) == (0, 0, 0) => SlotKind::Recovery,
            _ => return Err(Error::Corrupt),
        };
        Ok(Self {
            kind,
            salt: r.take()?,
            nonce: r.take()?,
            wrapped: r.take()?,
        })
    }

    pub fn aad(&self, vault_id: &[u8; 16]) -> Vec<u8> {
        let mut aad = Vec::with_capacity(58);
        aad.extend_from_slice(MAGIC);
        aad.extend_from_slice(&VERSION.to_le_bytes());
        aad.extend_from_slice(vault_id);
        aad.extend_from_slice(&self.to_bytes()[..SLOT_META_LEN]);
        aad
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub vault_id: [u8; 16],
    pub revision: u64,
    pub password: Slot,
    pub recovery: Option<Slot>,
}

impl Header {
    /// Dosyanın gövde nonce'undan önceki kısmı; aynı zamanda gövde AAD'sidir.
    pub fn to_bytes(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER_LEN + 2 * SLOT_LEN);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.push(1 + u8::from(self.recovery.is_some()));
        out.push(0);
        out.extend_from_slice(&self.vault_id);
        out.extend_from_slice(&self.revision.to_le_bytes());
        out.extend_from_slice(&self.password.to_bytes());
        if let Some(slot) = self.recovery {
            out.extend_from_slice(&slot.to_bytes());
        }
        out
    }
}

pub struct ParsedFile<'a> {
    pub header: Header,
    pub aad: &'a [u8],
    pub nonce: [u8; NONCE_LEN],
    pub sealed: &'a [u8],
}

pub fn parse(file: &[u8]) -> Result<ParsedFile<'_>, Error> {
    if file.len() > MAX_FILE_LEN {
        return Err(Error::Corrupt);
    }
    let mut r = Reader(file);
    if &r.take::<8>()? != MAGIC {
        return Err(Error::Corrupt);
    }
    if u16::from_le_bytes(r.take()?) != VERSION {
        return Err(Error::UnsupportedVersion);
    }
    let [count, reserved] = r.take()?;
    if !(1..=2).contains(&count) || reserved != 0 {
        return Err(Error::Corrupt);
    }
    let vault_id = r.take()?;
    let revision = u64::from_le_bytes(r.take()?);
    let password = Slot::parse(&r.take::<SLOT_LEN>()?)?;
    let recovery = if count == 2 {
        Some(Slot::parse(&r.take::<SLOT_LEN>()?)?)
    } else {
        None
    };
    if !matches!(password.kind, SlotKind::Password(_))
        || recovery.is_some_and(|s| s.kind != SlotKind::Recovery)
    {
        return Err(Error::Corrupt);
    }
    let aad = &file[..file.len() - r.0.len()];
    let nonce = r.take()?;
    if r.0.len() < TAG_LEN {
        return Err(Error::Corrupt);
    }
    Ok(ParsedFile {
        header: Header {
            vault_id,
            revision,
            password,
            recovery,
        },
        aad,
        nonce,
        sealed: r.0,
    })
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let (head, rest) = self.0.split_first_chunk::<N>().ok_or(Error::Corrupt)?;
        self.0 = rest;
        Ok(*head)
    }
}
