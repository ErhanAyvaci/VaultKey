use std::fmt;

/// Hiçbir hata kasa içeriği, parola veya anahtar taşımaz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    WrongKeyOrCorrupt,
    Corrupt,
    UnsupportedVersion,
    NewerContentSchema,
    KdfParamsOutOfBounds,
    VaultFull,
    InvalidEntry,
    PasswordTooShort,
    PasswordTooLong,
    PasswordTooCommon,
    PasswordReused,
    InvalidRecoveryKey,
    RecoveryNotEnabled,
    RecoveryKeyReused,
    StaleWrite,
    RevisionOverflow,
    RandomUnavailable,
    OutOfMemory,
    Internal,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::WrongKeyOrCorrupt => "Parola veya kurtarma anahtarı yanlış ya da dosya bozuk.",
            Self::Corrupt => "Kasa dosyası bozuk.",
            Self::UnsupportedVersion => "Kasa dosyası sürümü desteklenmiyor.",
            Self::NewerContentSchema => "Bu kasa için VaultKey'in daha yeni bir sürümü gerekli.",
            Self::KdfParamsOutOfBounds => "Kasa dosyasındaki anahtar türetme ayarları geçersiz.",
            Self::VaultFull => "Kasa dolu.",
            Self::InvalidEntry => "Kayıt geçersiz veya alan sınırını aşıyor.",
            Self::PasswordTooShort => "Ana parola en az 12 karakter olmalı.",
            Self::PasswordTooLong => "Ana parola çok uzun.",
            Self::PasswordTooCommon => "Ana parola çok kolay tahmin edilebilir.",
            Self::PasswordReused => "Kurtarmadan sonra eski ana parola yeniden kullanılamaz.",
            Self::InvalidRecoveryKey => "Kurtarma anahtarı hatalı yazılmış.",
            Self::RecoveryNotEnabled => "Bu kasada kurtarma anahtarı yok.",
            Self::RecoveryKeyReused => "Eski kurtarma anahtarı yeniden kullanılamaz.",
            Self::StaleWrite => "Kasa bu arada değişti; işlem durduruldu.",
            Self::RevisionOverflow => "Kasa revizyon sınırına ulaştı.",
            Self::RandomUnavailable => "Güvenli rastgele sayı üretilemedi.",
            Self::OutOfMemory => "Yeterli bellek yok.",
            Self::Internal => "Beklenmeyen iç hata.",
        })
    }
}

impl std::error::Error for Error {}
