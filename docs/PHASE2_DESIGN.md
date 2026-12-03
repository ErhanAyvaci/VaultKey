# Aşama 2 Tasarım Eki

Durum: **Tamamlandı. Biçim v1 ve içerik şeması 1 donduruldu (2026-12-03).** `tests/vectors` altındaki vektörler değiştirilmez; sonraki her değişiklik yeni sürüm ve açık geçiş gerektirir. Kod incelemesini bir yapay zekâ ajanı yaptı; bağımsız profesyonel denetim değildir. ARCHITECTURE.md "Aşama kapıları" bölümündeki Aşama 2 maddelerini kapatmak içindir.

## Kapsam
`crates/vaultkey-core`: anahtar türetme, biçim v1 ayrıştırma/yazma, gövde şeması, oluşturma/açma/kaydetme/anahtar değişikliği. Yalnızca bayt dizileri üzerinde çalışır; dosya, saat, ağ ve Tauri bilmez. `unsafe` yasaktır. Dosya yazma Aşama 3'tedir.

## Gövde düz metni (içerik şeması 1)
Kodlama: UTF-8 JSON. Gerekçe: denetlenmesi kolay, yaygın ve bakımlı ayrıştırıcı (`serde_json`).

```
{ "schema": 1, "saved_at": <unix saniye>, "entries": [
  { "id": "<32 küçük hex>", "title": "", "username": "", "password": "",
    "website": "", "notes": "", "tags": [""],
    "created_at": <unix saniye>, "updated_at": <unix saniye> } ] }
```

- Tüm alanlar zorunludur. Bilinmeyen alan, yinelenen alan, yinelenen kimlik ve sondaki fazla veri reddedilir.
- Sınırlar (UTF-8 bayt): başlık ve kullanıcı adı 512, parola 4096, web sitesi 2048, notlar 65536; en çok 32 etiket, her biri 1-64; en çok 10000 kayıt. Başlık boş olamaz.
- Zamanlar `u64`, kimlik 16 rastgele bayttır. `schema` 0 reddedilir. Kayıtlar yalnızca JSON nesnesi olabilir, dizi biçimi reddedilir.
- Düz metin üst sınırı, kurtarma yuvası olmasa da iki yuvaya göre hesaplanır: 64 MiB - 284 bayt. Aşılırsa "kasa dolu" hatası verilir; denetim kayıt değiştirilirken de yapılır.
- Dosyanın tamamı en çok 64 MiB. Sınırlar hem okurken hem yazarken uygulanır.
- Önce yalnızca `schema` okunur. Daha yeni şema "daha yeni sürüm gerekli" hatası verir. Eski şema bellekte yükseltilir, ilk normal kayıtta yazılır; `.prev` eski hali tutar.
- `saved_at` kimliği doğrulanmış veridir, ancak yazan bilgisayarın saatine bağlıdır. Saat çağırandan alınır.

## Bellek
- Anahtarlar, parola, kurtarma anahtarı ve düz metin `Zeroizing` içindedir; kayıt alanları düşerken silinir. Sır taşıyan türler `Debug` ile içerik göstermez.
- Argon2 çalışma belleği `Zeroizing<Vec<Block>>` olarak `try_reserve_exact` ile ayrılır ve `hash_password_into_with_memory` kullanılır. Kütüphanenin `zeroize` özelliği bu belleği kendiliğinden silmez.
- Düz metnin boyutu sayan yazıcıyla ölçülür, etiket dahil tek tampon ayrılır, yerinde şifrelenir ve çözülür.
- `serde_json` kaçışlı dizeleri çözerken silinmeyen geçici tampon kullanabilir; bilinen sınırdır.
- `serde_json` hataları içerik taşıyabildiği için saklanmaz, içeriksiz hata türüne çevrilir. `Value`, `flatten` ve `untagged` kullanılmaz.

- Anahtarlar heap'te durur. İşlem sırasında kütüphanelerde ve yığında kısa ömürlü kopyalar kalabilir. ASCII olmayan parolalarda NFC kütüphanesinin iç tamponu silinmez. Bunlar bilinen sınırlardır.

## Oturum ve kaydetme
- Kaydetme ve anahtar değişikliği iki aşamalıdır: `prepare` iki ayrı parça verir. `WriteJob` yalnızca şifreli baytları ve özetleri taşır, yazıcıya gider. `PendingCommit` sır taşır, oturum kilidi altında kalır ve kilitlenince düşürülür. Oturum yalnızca yazma başarılı olunca `commit` ile ilerler. Bekleyen durum düşürülürse oturum aynı kalır.
- Oturum, son okunan veya yazılan dosyanın tam SHA-256 özetini tutar.
- Kurtarma anahtarıyla açılış ayrı bir tür döndürür; anahtar değişikliği yapılmadan normal kayıt yapılamaz. Eski parola ve eski kurtarma anahtarı yeniden seçilemez.
- Anahtar değişikliğinde kurtarmanın akıbeti `RecoveryChange` ile açıkça seçilir.
- `Entry` bütün olarak bilerek `Serialize` değildir. Tek bir alan (`SecretText`) yine döndürülebilir; Aşama 4 incelemesi sır döndüren komutları tek tek sayar. Arayüze gidecek parolasız özet türü Aşama 4'te eklenir.
- Anahtar değişikliğinde m ve t mevcut değerin altına inmez.

## Ana parola
- Ham girdi ve NFC sonucu ayrı ayrı en çok 1024 bayttır; NFC tamponu önceden ayrılır.
- Yalnızca yeni parolada: en az 12 karakter, en az 5 farklı karakter, yaygın parola listesinde bulunmama (büyük/küçük ve Türkçe harf farkı gözetmeden), tekrar veya ardışık dizi olmama. Gerçek kullanımdan önce kaynağı ve lisansı belli daha geniş bir liste eklenecek. Liste bu proje için elle yazılmış kısa bir listedir (MIT); kapsamlı sızıntı listesi değildir.

## Kurtarma anahtarı kodlaması
32 rastgele bayt + 3 bayt sağlama (SHA-256("VaultKey/v1/recovery-check" || anahtar) ilk 3 baytı) = 35 bayt = 56 Base32 karakteri (RFC 4648, dolgusuz), 4'erli gruplar. Girişte boşluk ve tire atlanır, yalnızca ASCII harfler büyütülür; Türkçe klavye için `ı` ve `İ` de `I` sayılır. Diğer karakterler reddedilir. Sağlama yalnızca yazım hatası içindir.

## Dosya değiştirme (Aşama 3'te kodlanacak, seçim şimdi)
`ReplaceFileW` yerine aynı klasörde Rust `std::fs::rename` (Windows'ta var olanı değiştirir, `unsafe` gerekmez):
1. `<kasa>.vkey.tmp` `create_new` ile açılır, yazılır, `sync_all`, yeniden okunup doğrulanır.
2. Geçerli kasa `<kasa>.vkey.prev.tmp` olarak kopyalanır, `sync_all`, `.prev` üzerine taşınır.
3. `.tmp` asıl ad üzerine taşınır. Asıl adın boş kalması beklenmez; garanti değildir, açılış kurtarması bunu kapsar.
- Dosyanın tam SHA-256 özeti, oturumdaki özetle 2. adımdan önce, `.prev.tmp` üzerinde ve her taşıma denemesinden önce karşılaştırılır. Böylece bozulmuş dosya sağlam `.prev` üzerine yazılmaz.
- Kalıntı `.tmp`, yazıcı kilidi altında ve asıl dosya doğrulanmışsa silinip bir kez yeniden denenir.
- Windows hata kodları 5, 32 ve 33 en çok 2 saniye yeniden denenir; diğerleri hemen durdurur. Hata halinde asıl dosya değişmez.
- Elektrik kesintisinde değiştirmenin diske ulaştığı garanti edilemez; eski veya yeni dosyanın kalması beklenir. Açılış kurtarması bunun içindir.

## Argon2
Ölçüm sonucu aşağıya yazılır; parametreler biçim dondurulmadan sabitlenir.

Geliştirme bilgisayarı (6 çekirdek, 16 GB), `argon2` 0.6.0, t=3, 5 ölçümün ortancası:

| Bellek | p=1 | p=4, `parallel` kapalı | p=4, `parallel` açık |
|---|---|---|---|
| 64 MiB | 70 ms | 74 ms | 31 ms |
| 128 MiB | 158 ms | 162 ms | 64 ms |
| 256 MiB | 338 ms | 346 ms | 145 ms |

**Öneri: m=128 MiB, t=3, p=1, `parallel` kapalı.** 64 MiB başlangıç değerinin iki katı bellek kullanır, `rayon` bağımlılığı gerektirmez ve OWASP alt sınırının üzerindedir. 256 MiB, düşük bellekli telefonlarda ayırma hatası riski nedeniyle seçilmedi. Telefonda ölçülmedi; iOS otomatik doldurma uzantılarının bellek sınırına sığmayabilir (kapsam dışı, doğrulanmadı). Okuma sınırları ARCHITECTURE.md'deki gibidir.

## Bağımlılıklar
`argon2` 0.6 (`zeroize`), `chacha20poly1305` 0.11 (`zeroize`), `blake2` 0.11 (yalnızca `zeroize` özelliğini açmak için), `hkdf` 0.13, `hmac` ve `sha2` 0.11 (`zeroize`), `zeroize`, `getrandom` 0.4, `unicode-normalization`, `serde`, `serde_json`. Varsayılan özellikler gereksizse kapatılır. Rastgelelik hatası işlemi durdurur. Base32 için küçük, test vektörlü yerel kodlayıcı kullanılır (kripto değildir).
