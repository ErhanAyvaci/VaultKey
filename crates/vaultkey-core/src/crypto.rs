//! Kütüphane çağrılarının tek yeri. Özel kripto içermez.

use argon2::{Algorithm, Argon2, Block, Params, Version};
use chacha20poly1305::aead::{AeadInOut, KeyInit};
use chacha20poly1305::{Tag, XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::Error;

pub const TAG_LEN: usize = 16;
pub const NONCE_LEN: usize = 24;
pub const SALT_LEN: usize = 16;
pub const RECOVERY_INFO: &[u8] = b"VaultKey/v1/recovery-kek";

/// Heap'te durur; sahibi taşınınca yığında silinmemiş kopya bırakmaz.
pub type Key = Box<Zeroizing<[u8; 32]>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KdfParams {
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
}

impl KdfParams {
    pub const DEFAULT: Self = Self {
        m_kib: 128 * 1024,
        t: 3,
        p: 1,
    };

    pub fn check(self) -> Result<Self, Error> {
        let ok = (64 * 1024..=1024 * 1024).contains(&self.m_kib)
            && (3..=10).contains(&self.t)
            && (1..=8).contains(&self.p);
        if ok {
            Ok(self)
        } else {
            Err(Error::KdfParamsOutOfBounds)
        }
    }
}

pub fn random<const N: usize>() -> Result<[u8; N], Error> {
    let mut out = [0u8; N];
    getrandom::fill(&mut out).map_err(|_| Error::RandomUnavailable)?;
    Ok(out)
}

pub fn random_key() -> Result<Key, Error> {
    let mut key = Key::default();
    getrandom::fill(key.as_mut_slice()).map_err(|_| Error::RandomUnavailable)?;
    Ok(key)
}

pub fn password_kek(
    password: &[u8],
    salt: &[u8; SALT_LEN],
    params: KdfParams,
) -> Result<Key, Error> {
    let params = params.check()?;
    let params = Params::new(params.m_kib, params.t, params.p, Some(32))
        .map_err(|_| Error::KdfParamsOutOfBounds)?;
    let blocks = params.block_count();
    // argon2 kendi ayırdığı belleği silmez; bu yüzden bellek burada ayrılır ve silinir.
    let mut memory: Zeroizing<Vec<Block>> = Zeroizing::new(Vec::new());
    memory
        .try_reserve_exact(blocks)
        .map_err(|_| Error::OutOfMemory)?;
    memory.resize(blocks, Block::default());
    let mut kek = Key::default();
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into_with_memory(password, salt, kek.as_mut_slice(), memory.as_mut_slice())
        .map_err(|_| Error::Internal)?;
    Ok(kek)
}

pub fn recovery_kek(recovery: &[u8; 32], salt: &[u8; SALT_LEN]) -> Result<Key, Error> {
    let mut kek = Key::default();
    Hkdf::<Sha256>::new(Some(salt), recovery)
        .expand(RECOVERY_INFO, kek.as_mut_slice())
        .map_err(|_| Error::Internal)?;
    Ok(kek)
}

/// `buffer` düz metnini yerinde şifreler ve etiketi döndürür.
pub fn seal(
    key: &Key,
    nonce: &[u8; NONCE_LEN],
    aad: &[u8],
    buffer: &mut [u8],
) -> Result<[u8; TAG_LEN], Error> {
    cipher(key)?
        .encrypt_inout_detached(&XNonce::from(*nonce), aad, buffer.into())
        .map(Into::into)
        .map_err(|_| Error::Internal)
}

/// `sealed` = şifreli metin + etiket. Doğrulanmazsa hiçbir veri döndürmez.
pub fn open(
    key: &Key,
    nonce: &[u8; NONCE_LEN],
    aad: &[u8],
    sealed: &[u8],
) -> Result<Zeroizing<Vec<u8>>, Error> {
    let split = sealed.len().checked_sub(TAG_LEN).ok_or(Error::Corrupt)?;
    let (ciphertext, tag) = sealed.split_at(split);
    let tag: [u8; TAG_LEN] = tag.try_into().map_err(|_| Error::Corrupt)?;
    let mut buffer = Zeroizing::new(Vec::new());
    buffer
        .try_reserve_exact(split)
        .map_err(|_| Error::OutOfMemory)?;
    buffer.extend_from_slice(ciphertext);
    cipher(key)?
        .decrypt_inout_detached(
            &XNonce::from(*nonce),
            aad,
            buffer.as_mut_slice().into(),
            &Tag::from(tag),
        )
        .map_err(|_| Error::WrongKeyOrCorrupt)?;
    Ok(buffer)
}

fn cipher(key: &Key) -> Result<XChaCha20Poly1305, Error> {
    XChaCha20Poly1305::new_from_slice(key.as_slice()).map_err(|_| Error::Internal)
}

pub fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().into()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn xchacha20poly1305_draft_vector() {
        let key = Box::new(Zeroizing::new(std::array::from_fn(|i| 0x80 + i as u8)));
        let nonce = std::array::from_fn(|i| 0x40 + i as u8);
        let aad = [
            0x50, 0x51, 0x52, 0x53, 0xc0, 0xc1, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7,
        ];
        let plain = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";
        let mut buffer = plain.to_vec();
        let tag = seal(&key, &nonce, &aad, &mut buffer).unwrap();
        assert_eq!(hex(&buffer[..16]), "bd6d179d3e83d43b9576579493c0e939");
        assert_eq!(hex(&tag), "c0875924c1c7987947deafd8780acf49");
        buffer.extend_from_slice(&tag);
        assert_eq!(open(&key, &nonce, &aad, &buffer).unwrap().as_slice(), plain);
    }

    #[test]
    fn argon2id_rfc9106_vector() {
        let params = argon2::ParamsBuilder::new()
            .m_cost(32)
            .t_cost(3)
            .p_cost(4)
            .output_len(32)
            .data(argon2::AssociatedData::new(&[4; 12]).unwrap())
            .build()
            .unwrap();
        let mut memory = vec![Block::default(); params.block_count()];
        let mut out = [0u8; 32];
        Argon2::new_with_secret(&[3; 8], Algorithm::Argon2id, Version::V0x13, params)
            .unwrap()
            .hash_password_into_with_memory(&[1; 32], &[2; 16], &mut out, memory.as_mut_slice())
            .unwrap();
        assert_eq!(
            hex(&out),
            "0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659"
        );
    }

    #[test]
    fn hkdf_rfc5869_case_1() {
        let salt: Vec<u8> = (0..=0x0c).collect();
        let info: Vec<u8> = (0xf0..=0xf9).collect();
        let mut okm = [0u8; 42];
        Hkdf::<Sha256>::new(Some(&salt), &[0x0b; 22])
            .expand(&info, &mut okm)
            .unwrap();
        assert_eq!(
            hex(&okm),
            "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865"
        );
    }

    #[test]
    fn kdf_bounds() {
        let base = KdfParams::DEFAULT;
        for bad in [
            KdfParams {
                m_kib: 64 * 1024 - 1,
                ..base
            },
            KdfParams {
                m_kib: 1024 * 1024 + 1,
                ..base
            },
            KdfParams { t: 2, ..base },
            KdfParams { t: 11, ..base },
            KdfParams { p: 0, ..base },
            KdfParams { p: 9, ..base },
        ] {
            assert_eq!(bad.check(), Err(Error::KdfParamsOutOfBounds));
        }
        assert!(base.check().is_ok());
    }
}
