# Yol Haritası

| Aşama | İş | Çıkış ölçütü |
|---|---|---|
| 0 | Dokümanlar, ajanlar, git | Bağımsız tasarım incelemesi ve kullanıcı onayı |
| 1 | Rust ve C++ Build Tools (onayla), Tauri iskeleti, en az yetki | Derleme, lint, test ve bağımlılık denetimi |
| 2 | `vaultkey-core`: kripto ve biçim | SECURITY.md testleri ve ikinci inceleme |
| 3 | Kasa oluşturma, kilit, kurtarma, otomatik kilit | Yarış ve kurtarma testleri |
| 4 | Kayıtlar, arama, etiketler, parola üretici | Uçtan uca testler, erişilebilirlik |
| 5 | Pano, yedek, geri yükleme | Başarısız geri yükleme testi ve inceleme |
| 6 | Son inceleme, kurulum paketi | Yayımlama için ayrı kullanıcı onayı |
| 7 | Mobil (MVP sonrası) | Platform seçimi, mobil tehdit modeli, ayrı onay |

## Durum (2026-12-03)
- Aşama 0: tamamlandı, kullanıcı onayladı.
- Aşama 1: tamamlandı. Lint, tip kontrolü, 4 test, üretim derlemesi ve Windows'ta açılış denendi.
- Bağımlılık denetimi: npm 0 açık; `cargo audit` 0 açık, 1 uyarı (`chrono` bakımsız, RUSTSEC-2026-0543; `cargo tree` Windows derlemesinde göstermiyor).
- Aşama 2: tamamlandı. 28 Rust testi ve 6 arayüz/biçim testi geçti; biçim v1 donduruldu.
- Sırada: ARCHITECTURE içindeki Aşama 3 kapıları (dosya yazma, kilit, kasa ekranları).
