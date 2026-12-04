# Tehdit Modeli

Durum: **Kullanıcı onayladı** (2026-12-03)

## Korunan varlıklar
Kasa içeriği, ana parola, kurtarma anahtarı, türetilen anahtarlar (KEK), kasa anahtarı (DEK), yedekler.

## Güven sınırları
1. Kullanıcı ve WebView arayüzü
2. WebView ve Rust çekirdeği (Tauri komutları): arayüzden gelen her veri doğrulanır
3. Rust çekirdeği ve dosya sistemi: kasa dosyası güvenilmez girdidir
4. Uygulama ve işletim sistemi panosu

## Hedeflenen korumalar
| Tehdit | Önlem | Kalan risk |
|---|---|---|
| Kasa veya yedek dosyasının çalınması | Argon2id + AEAD | Zayıf ana parola çevrimdışı kırılabilir |
| Dosyanın kurcalanması | Başlık dahil kimlik doğrulama, hata halinde durma | Dosya silinebilir; yedek gerekir |
| KDF parametresinin düşürülmesi veya aşırı büyütülmesi | Kodda sabit alt ve üst sınır | Üst sınıra kadar yavaşlatma ve bellek tükenmesi mümkün |
| Açık bırakılan ekran | Otomatik kilit, çekirdekte zorlanan kilit durumu | Kilitlenene kadar geçen süre |
| Yarım kalan yazma | Geçici dosya, doğrulama, atomik değiştirme | Donanım arızası |
| Kötü niyetli web içeriği | Katı CSP, uzak içerik yok, en az yetki | WebView2 açıkları |
| Pano geçmişi ve bulut panosu | Windows hariç tutma biçimleri, ayarlanamazsa kopyalamama | Biçimlere uymayan programlar |
| Bağımlılık saldırısı | Az bağımlılık, lockfile, `cargo audit`, `npm audit` | Bilinmeyen açıklar |

## Kapsam dışı
- Kasa açıkken aynı kullanıcıyla çalışan zararlı yazılım, tuş kaydedici, ekran kaydı
- Yönetici yetkisi olan saldırgan, bellek dökümü, takas veya hazırda bekletme dosyası
- Kullanıcının parolasını vermesi (oltalama veya zorlama)

## Bilinen sınırlar
- **Geri sarma:** Saldırgan kasayı eski ve geçerli bir kopyasıyla değiştirirse dosyanın kendisinden bu anlaşılamaz.
- **Eski yedekler ve kopyalar:** Parola değişikliği bunları iptal etmez; yerel önceki sürüm silinse de kalıntısı olabilir; eski parola veya eski kurtarma anahtarıyla açılırlar.
- **Bellek:** Rust tarafında sırlar `zeroize` ile silinir, ancak tüm kopyaların silindiği garanti edilemez. JavaScript dizeleri güvenilir biçimde silinemez.
- **Pano:** Temizleme garanti değildir; başka programlar içeriği saklamış olabilir.
- **Meta veri:** Dosya boyutu ve değişiklik zamanı gizlenmez.
- **Çökme dökümü:** WebView2 veya VaultKey.exe çökerse döküm bellekteki sırları içerebilir. Microsoft'a gönderim kapatılır, WebView2 dökümleri en iyi çabayla silinir (PHASE3_DESIGN Kapı 1). Silinmeden önce diskte kalan döküm ve Windows'un başka yollarla topladığı tanılama verisi kapsam dışıdır.
