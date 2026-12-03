//! Ana parolanın normalize edilmesi ve yeni parola politikası.

use unicode_normalization::UnicodeNormalization;
use zeroize::Zeroizing;

use crate::Error;

const MAX_BYTES: usize = 1024;
const MIN_CHARS: usize = 12;
const MIN_DISTINCT: usize = 5;

/// `fold` sonrası biçimde yazılır. Elle yazılmış kısa liste; kapsamlı bir sızıntı listesi değildir.
const COMMON: &[&str] = &[
    "123456789012",
    "1234567890123",
    "12345678901234",
    "123456789123",
    "qwertyuiop12",
    "qwertyuiop123",
    "qwerty123456",
    "qwerty1234567",
    "1q2w3e4r5t6y",
    "1qaz2wsx3edc",
    "password1234",
    "password12345",
    "password123456",
    "passwordpassword",
    "adminadmin123",
    "administrator",
    "letmein12345",
    "iloveyou1234",
    "welcome12345",
    "abcdefghijkl",
    "abcdefghijklm",
    "abcd12345678",
    "abc123456789",
    "parola123456",
    "parola1234567",
    "parolaparola",
    "sifre1234567",
    "sifre12345678",
    "benimparolam",
    "benimsifrem1",
    "galatasaray1905",
    "fenerbahce1907",
    "besiktas1903",
    "trabzonspor1967",
    "trabzonspor61",
    "istanbul1453",
    "istanbul3434",
    "turkiye12345",
    "seniseviyorum",
    "vaultkey1234",
    "correcthorsebatterystaple",
];

pub struct MasterPassword(Zeroizing<String>);

impl MasterPassword {
    /// Var olan kasayı açmak için: yalnızca sınır ve NFC, politika yok.
    pub fn normalize(raw: &str) -> Result<Self, Error> {
        if raw.len() > MAX_BYTES {
            return Err(Error::PasswordTooLong);
        }
        // NFC, UTF-8 boyutunu en çok 3 katına çıkarır; tampon büyüyüp kopya bırakmaz.
        // ASCII zaten NFC'dir; NFC kütüphanesinin silinmeyen iç tamponuna girmez.
        let mut out = Zeroizing::new(String::with_capacity(raw.len() * 3));
        if raw.is_ascii() {
            out.push_str(raw);
        } else {
            for c in raw.nfc() {
                out.push(c);
            }
        }
        if out.len() > MAX_BYTES {
            return Err(Error::PasswordTooLong);
        }
        Ok(Self(out))
    }

    pub fn new_for_vault(raw: &str) -> Result<Self, Error> {
        let password = Self::normalize(raw)?;
        password.check_policy()?;
        Ok(password)
    }

    fn check_policy(&self) -> Result<(), Error> {
        if self.0.chars().count() < MIN_CHARS {
            return Err(Error::PasswordTooShort);
        }
        let mut distinct = Zeroizing::new(['\0'; MIN_DISTINCT]);
        let mut found = 0;
        for c in self.0.chars() {
            if !distinct[..found].contains(&c) {
                distinct[found] = c;
                found += 1;
                if found == MIN_DISTINCT {
                    break;
                }
            }
        }
        let folded = fold(&self.0);
        let common = COMMON.iter().any(|c| c.chars().eq(folded.iter().copied()));
        if found < MIN_DISTINCT || common || is_repeated(&folded) || is_sequence(&folded) {
            return Err(Error::PasswordTooCommon);
        }
        Ok(())
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

/// Karşılaştırma için küçük harf ve Türkçe harf katlaması.
fn fold(password: &str) -> Zeroizing<Vec<char>> {
    let mut out = Zeroizing::new(Vec::with_capacity(password.len() * 3));
    for c in password.chars() {
        match c {
            'I' | 'İ' | 'ı' => out.push('i'),
            'ş' | 'Ş' => out.push('s'),
            'ğ' | 'Ğ' => out.push('g'),
            'ü' | 'Ü' => out.push('u'),
            'ö' | 'Ö' => out.push('o'),
            'ç' | 'Ç' => out.push('c'),
            other => out.extend(other.to_lowercase()),
        }
    }
    out
}

/// Kısa bir parçanın tekrarı: `1234512345123`, `abcabcabcabc`.
fn is_repeated(chars: &[char]) -> bool {
    (1..=chars.len() / 2).any(|period| chars.iter().zip(&chars[period..]).all(|(a, b)| a == b))
}

/// Baştan sona artan veya azalan dizi: `abcdefghijkl`, `567890123456`.
fn is_sequence(chars: &[char]) -> bool {
    let follows = |a: char, b: char| (a, b) == ('9', '0') || a as u32 + 1 == b as u32;
    chars.windows(2).all(|w| follows(w[0], w[1])) || chars.windows(2).all(|w| follows(w[1], w[0]))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn policy() {
        let check = |p: &str| MasterPassword::new_for_vault(p).map(|_| ());
        assert_eq!(check("kisa-parola"), Err(Error::PasswordTooShort));
        assert_eq!(check("aaaaaaaaaaaaaaaa"), Err(Error::PasswordTooCommon));
        for common in [
            "Parola123456",
            "Şifre1234567",
            "ŞİFRE1234567",
            "SIFRE1234567",
            "1234512345123",
            "567890123456",
            "lkjihgfedcba",
        ] {
            assert_eq!(check(common), Err(Error::PasswordTooCommon), "{common}");
        }
        assert_eq!(check(&"aB3-x".repeat(300)), Err(Error::PasswordTooLong));
        assert_eq!(check("mavi kedi uzun yol"), Ok(()));
    }

    #[test]
    fn nfc_makes_equivalent_input_equal() {
        let composed = MasterPassword::normalize("şifre-örnek").unwrap();
        let decomposed = MasterPassword::normalize("s\u{327}ifre-o\u{308}rnek").unwrap();
        assert_eq!(composed.as_bytes(), decomposed.as_bytes());
    }

    #[test]
    fn length_limit_also_applies_after_nfc() {
        // U+0958 NFC'de 3 bayttan 6 bayta çıkar.
        let raw = "\u{958}".repeat(300);
        assert!(raw.len() <= MAX_BYTES);
        assert_eq!(
            MasterPassword::normalize(&raw).map(|_| ()),
            Err(Error::PasswordTooLong)
        );
        assert!(MasterPassword::normalize(&"x".repeat(MAX_BYTES)).is_ok());
        assert!(MasterPassword::normalize(&"x".repeat(MAX_BYTES + 1)).is_err());
    }
}
