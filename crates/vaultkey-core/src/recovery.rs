//! Kurtarma anahtarı ve yazılabilir gösterimi (RFC 4648 Base32, dolgusuz).

use std::fmt;

use zeroize::{Zeroize, Zeroizing};

use crate::Error;
use crate::crypto::{self, Key};

const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
const CHECK_CONTEXT: &[u8] = b"VaultKey/v1/recovery-check";
const RAW_LEN: usize = 35;
const CHARS: usize = 56;

pub struct RecoveryKey(Key);

impl fmt::Debug for RecoveryKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RecoveryKey(gizli)")
    }
}

impl RecoveryKey {
    pub fn generate() -> Result<Self, Error> {
        crypto::random_key().map(Self)
    }

    /// 4'erli gruplar halinde 56 karakter. Yalnızca kullanıcıya göstermek içindir.
    pub fn to_display(&self) -> Zeroizing<String> {
        let mut raw = Zeroizing::new([0u8; RAW_LEN]);
        raw[..32].copy_from_slice(self.0.as_slice());
        raw[32..].copy_from_slice(&checksum(&self.0));
        let mut out = Zeroizing::new(String::with_capacity(CHARS + CHARS / 4));
        let mut count = 0;
        for chunk in raw.as_chunks::<5>().0 {
            let mut bits = chunk.iter().fold(0u64, |acc, b| (acc << 8) | u64::from(*b));
            for shift in (0..8).rev() {
                if count > 0 && count % 4 == 0 {
                    out.push('-');
                }
                out.push(char::from(ALPHABET[(bits >> (shift * 5)) as usize & 31]));
                count += 1;
            }
            bits.zeroize();
        }
        out
    }

    pub fn parse(input: &str) -> Result<Self, Error> {
        let mut raw = Zeroizing::new([0u8; RAW_LEN]);
        let mut count = 0usize;
        let mut bits = Zeroizing::new(0u64);
        for c in input.chars() {
            let c = match c {
                '-' | ' ' | '\t' | '\r' | '\n' => continue,
                'ı' | 'İ' => 'I',
                other => other.to_ascii_uppercase(),
            };
            let value = ALPHABET
                .iter()
                .position(|a| char::from(*a) == c)
                .ok_or(Error::InvalidRecoveryKey)?;
            if count == CHARS {
                return Err(Error::InvalidRecoveryKey);
            }
            *bits = (*bits << 5) | value as u64;
            count += 1;
            if count.is_multiple_of(8) {
                let start = (count / 8 - 1) * 5;
                for i in 0..5 {
                    raw[start + i] = (*bits >> (8 * (4 - i))) as u8;
                }
                *bits = 0;
            }
        }
        if count != CHARS {
            return Err(Error::InvalidRecoveryKey);
        }
        let mut key = Key::default();
        key.copy_from_slice(&raw[..32]);
        if checksum(&key) != raw[32..] {
            return Err(Error::InvalidRecoveryKey);
        }
        Ok(Self(key))
    }

    pub(crate) fn bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

/// Yalnızca yazım hatasını yakalar; güvenlik sağlamaz.
fn checksum(key: &Key) -> [u8; 3] {
    let digest = crypto::sha256(&[CHECK_CONTEXT, key.as_slice()]);
    [digest[0], digest[1], digest[2]]
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_tolerant_input() {
        let key = RecoveryKey::generate().unwrap();
        let shown = key.to_display();
        assert_eq!(shown.len(), 56 + 13);
        assert_eq!(RecoveryKey::parse(&shown).unwrap().bytes(), key.bytes());
        let messy = shown.to_lowercase().replace('-', " ").replace('i', "ı");
        assert_eq!(RecoveryKey::parse(&messy).unwrap().bytes(), key.bytes());
    }

    #[test]
    fn base32_matches_rfc4648_vector() {
        // "fooba" -> MZXW6YTB
        let mut raw = Key::default();
        raw[..5].copy_from_slice(b"fooba");
        assert!(RecoveryKey(raw).to_display().starts_with("MZXW-6YTB-"));
    }

    #[test]
    fn rejects_typos() {
        let shown = RecoveryKey::generate().unwrap().to_display();
        let first = if shown.starts_with('A') { "B" } else { "A" };
        let typo = format!("{first}{}", &shown[1..]);
        let long = format!("{}A", shown.as_str());
        for bad in [typo.as_str(), long.as_str(), &shown[..60], "", "1", "ş"] {
            assert_eq!(
                RecoveryKey::parse(bad).unwrap_err(),
                Error::InvalidRecoveryKey
            );
        }
    }
}
