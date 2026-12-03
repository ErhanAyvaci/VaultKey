# Mimari

Durum: **Kullanıcı tasarımı onayladı (2026-12-03).** Aşağıdaki "Aşama kapıları" kapanmadan ilgili kod yazılmaz.

## Katmanlar
```
React arayüzü          Sır tutmayan görünüm durumu
   | dar Tauri komutları, doğrulanan girdi
Uygulama hizmetleri    Oturum, otomatik kilit, pano
   |
vaultkey-core (Rust)   Alan kuralları, kripto, biçim; Tauri'den bağımsız
   |
Platform bağdaştırıcı  Dosya, pano, işletim sistemi olayları
```
Çekirdeğin Tauri'den ve Windows'tan bağımsız bir crate olması mobilde yeniden kullanım içindir.

## Teknoloji
- Tauri 2.13.0 (Aşama 1'de derlendi; Rust 1.100.1), React, strict TypeScript, Vite, Tailwind
- Rust adayları: `argon2`, `chacha20poly1305`, `hkdf`, `sha2`, `zeroize`, işletim sistemi rastgelelik kaynağı. Kesin sürümler Aşama 1'de `cargo audit` ile seçilir.
- Denetim durumu: `chacha20poly1305` için bulunan tek denetim 2020'den ve eski sürüme ait. `argon2` için denetim bulunamadı.

## Anahtarlar
- **DEK:** 256 bit rastgele kasa anahtarı; içeriği şifreler.
- **Parola KEK:** Argon2id(NFC normalize edilmiş ana parola, 128 bit rastgele tuz), 256 bit çıktı.
- **Kurtarma KEK:** HKDF-SHA256(256 bit rastgele kurtarma anahtarı, rastgele tuz, sabit bağlam). Girdi zaten tam entropili olduğundan yavaş KDF gerekmez. Ana parola hiçbir zaman HKDF ile işlenmez.
- Her KEK, DEK'i ayrı bir yuvada XChaCha20-Poly1305 ile sarar.

### Argon2id
Başlangıç: m=64 MiB, t=3, p=4. RFC 9106'nın ikinci önerisidir ve OWASP alt sınırının (19 MiB, t=2, p=1) üzerindedir. İlk öneri olan 2 GiB, mobil için uygun görülmedi. Ölçüm Aşama 2'nin ilk işidir; değerler biçim dondurulmadan sabitlenir. Sonrasında m ve t azaltılamaz.
Dosyadan okunan değerler KDF çalışmadan sınanır: 64 MiB <= m <= 1 GiB, 3 <= t <= 10, 1 <= p <= 8. Sınır dışı dosya reddedilir.
- `argon2` için `zeroize` özelliği açılır. `parallel` ile p=4 veya p=1, bu ölçümle seçilir.
- Bellek, hata döndürebilen yolla ayrılır. Yeni kasalardaki yazma üst sınırı mobil cihazlara uygun belirlenir.

### Ana parola politikası
En az 12 karakter, en çok 1024 bayt (NFC sonrası UTF-8); kırpma yapılmaz. Yaygın parolalar yerel listeyle reddedilir, parola cümlesi önerilir.

## Kasa biçimi v1 (`.vkey`)
Tüm tam sayılar little-endian'dır. n = yuva sayısı.

| Ofset | Uzunluk | Alan |
|---|---|---|
| 0 | 8 | Sihirli değer: ASCII `VAULTKEY` |
| 8 | 2 | Biçim sürümü (u16) = 1 |
| 10 | 1 | Yuva sayısı (1 veya 2) |
| 11 | 1 | Ayrılmış = 0 |
| 12 | 16 | Rastgele kasa kimliği |
| 28 | 8 | Revizyon (u64) |
| 36 | 104 x n | Yuvalar |
| 36 + 104n | 24 | Gövde nonce |
| 60 + 104n | dosya sonuna kadar | Gövde şifreli metni ve 16 baytlık etiket |

Yuva düzeni (104 bayt):

| Ofset | Uzunluk | Alan |
|---|---|---|
| 0 | 1 | Tür: 1 parola, 2 kurtarma |
| 1 | 1 | KDF: 1 Argon2id v1.3, 2 HKDF-SHA256 |
| 2 | 2 | Ayrılmış = 0 |
| 4 | 12 | m (KiB), t, p (her biri u32); HKDF için hepsi 0 |
| 16 | 16 | Tuz |
| 32 | 24 | Nonce |
| 56 | 48 | Sarılmış DEK (32) ve etiket (16) |

- Yuva AAD: sihirli değer, biçim sürümü, kasa kimliği, yuvanın ilk 32 baytı. Revizyon ve yuva sayısı dahil değildir; normal kayıtta KEK bulunmadığından yuvalar aynen korunur.
- Gövde AAD: dosyanın 0. baytından gövde nonce'una kadar (nonce hariç). Önce yuvalar, sonra gövde yazılır; döngüsellik yoktur.
- HKDF info: ASCII `VaultKey/v1/recovery-kek`.
- Tam bir parola yuvası ve en çok bir kurtarma yuvası bulunur; sıra parola, kurtarmadır. Tür/KDF uyumsuzluğu, sıfır olmayan ayrılmış alan ve bilinmeyen sürüm reddedilir. Sona eklenen bayt gövde doğrulamasını bozar.
- En küçük dosya boyu 76 + 104n bayttır. Normal açılışta da azami dosya boyutu (öneri 64 MiB) uygulanır. HKDF çıktısı 32 bayttır.
- Her şifreleme yeni rastgele nonce kullanır. Revizyon taşarsa işlem durur.
- Yuva açılamazsa "parola yanlış veya dosya bozuk"; yapı bozuksa ya da DEK açılıp gövde doğrulanmazsa "dosya bozuk" denir.

## Yaşam döngüsü
- **Konum:** Varsayılan, kullanıcıya özel, eşitlenmeyen ve kaldırıcının silmediği yerel klasördür. Bulut klasörü seçilirse uyarılır.
- **Oluşturma:** Hedef dosya varsa durur. Kurtarma anahtarı üretilir, gösterilir, kullanıcıya doğrulatılır; kasa ancak sonra yazılır.
- **Kaydetme:** Aynı klasörde geçici dosya, diske boşaltma, yeniden okuyup doğrulama, atomik değiştirme. Bir önceki sürüm `<kasa>.vkey.prev` olarak tutulur (tam 1 adet).
- **Windows:** Değiştirme API'si ve hata kodları Aşama 2'den önce seçilir; paylaşım hatalarında sınırlı yeniden deneme yapılır. Açılışta asıl dosya yoksa geçici ve önceki sürüm aranır, kullanıcı onayıyla kurtarılır. Bu durumda boş kasa önerilmez.
- **Kilitleme:** Oturum kuşağı, mutex beklenmeden atomik artırılır. Kilit açma sonucu ve komutlar kuşağı denetler; eskiyse sonuç atılır. Disk G/Ç'si yalnızca şifreli anlık görüntüyle, oturum kilidi dışında ve ayrı yazma sırasında yapılır. Kaydedilmemiş taslak kilitlenince silinir; kullanıcı önceden uyarılır.
- **Yazma sırası:** Tek yazıcı vardır. Anahtar değişikliği ve geri yükleme kuyruğu boşaltıp özel yazma hakkı alır. Her yazma, değiştirmeden hemen önce diskteki dosyanın beklenen temel sürüm olduğunu (kimlik, revizyon, yuva baytları) denetler; uyuşmazsa durur.
- **Kalıntılar:** Başarılı kilit açmada `.prev` yuvaları asıl dosyadan farklıysa silme yeniden denenir, başarısızlık bildirilir. Artık geçici dosyalar da kapsanır.
- **Açılış kurtarması:** Aday dosya, parola veya kurtarma anahtarıyla tamamen çözülmeden asıl ada taşınmaz.
- **Otomatik kilit:** Varsayılan 5 dakika; uygulama kapanınca ve desteklenirse oturum kilitlenince veya uykuda.
- **Tek örnek:** İkinci uygulama örneği aynı kasayı yazamaz.

### Anahtar değişikliği (tek ortak işlem)
Parola değişikliği, kurtarma ile açma ve kurtarma anahtarını açma, yenileme veya kapatma aynı yolu izler:
1. Mevcut parola yeniden istenir (kurtarma akışında kurtarma anahtarı).
2. Yeni DEK üretilir. Kurtarma açık kalacaksa yeni kurtarma anahtarı üretilir, gösterilir ve doğrulatılır.
3. Tüm yuvalar ve gövde yeniden şifrelenir. Değiştirmeden önce her yuvanın DEK'i verdiği ve gövdenin açıldığı doğrulanır, sonra tek atomik yazmayla kaydedilir. Bundan önce iptal veya çökme olursa eski kasa aynen kalır.
4. Yeni dosya doğrulandıktan sonra `.prev` kullanıcıya bildirilerek silinir. SSD, bulut ve harici kopyaların kalabileceği söylenir. Parola sızdıysa kayıtlı parolaların da değiştirilmesi önerilir.

## Yedek ve geri yükleme
- **Yedek:** Kasa biçiminde tutarlı, şifreli bir kopyadır. Var olan dosyanın üzerine yazılmaz.
- **Geri yükleme:** Boyut sınırı (öneri 64 MiB), yapı denetimi, yedeğin parolası veya kurtarma anahtarıyla gövdenin tamamını çözme, kasa kimliği, revizyon ve tarihi gösterme, açık onay.
- Mevcut kasa ayrı adla korunur, değiştirme atomiktir ve oturum kilitlenir. Herhangi bir adım başarısızsa mevcut kasa değişmez.
- Yedek kurtarma anahtarıyla açıldıysa kasa değiştirme sonrası kilitli kalır; kurtarma anahtarıyla açılınca anahtar değişikliği zorunludur.
- Yedeğin kendi dönemindeki parola ve kurtarma anahtarının geçerli olacağı kullanıcıya söylenir.

## Kurtarma
**Öneri:** İsteğe bağlı, sağlama toplamı içeren Base32 kurtarma anahtarı; kâğıda yazdırılır. Kullanıldığında yeni ana parola ve yeni kurtarma anahtarı zorunludur. Yazdırma kuyruğu ve PDF kopya bırakabilir; elle yazma seçeneği de sunulur.

**E-posta veya SMS kodu neden önerilmiyor:** Kısa kod tek başına veriyi çözemez. Basit tasarımda sunucu, kasayı açmaya yarayan materyal tutar; kasa dosyasını da ele geçiren biri için bu büyük risktir. Paylaştırılmış anahtar veya HSM kullanan tasarımlar riski azaltır, ancak sunucu, hesap, güven ve sürekli bakım gerektirir. Bu, yerel MVP'ye ve CLAUDE.md bölüm 4'e uymaz. Kodu yalnızca yerelde denetlemek koruma sağlamaz, çünkü atlanabilir.

**Alternatifler:** Anahtarı iki ayrı güvenli yerde saklamak; ileride güvenilen kişilere bölünmüş anahtar (örneğin 3 parçadan 2'si), ayrı inceleme ve onayla.

## Arayüz ve Tauri
- Liste komutları parola ve not döndürmez; arama çekirdekte yapılır. Parola ve notlar yalnızca açık eylemle gelir.
- Ana parola, yeni kayıt sırları ve gösterilen kurtarma anahtarı WebView'den geçer; bu sınır belgelenir.
- WebView2 otomatik doldurma ve parola kaydetme kapalı, gizli mod açıktır. Parola kaydetme, Microsoft belgesine göre varsayılan olarak kapalıdır; wry bu ayara dokunmaz, gerçek form ile Aşama 3'te denenir.
- **Çökme dökümü (Aşama 1 bulgusu):** Gizli modda da WebView2 crashpad süreci çalışır ve `%LOCALAPPDATA%\app.vaultkey.desktop\EBWebView\Crashpad` klasörünü kullanır. Döküm, arayüz belleğindeki sırları içerebilir. Varsayılan ayarda gönderim işletim sistemi iznine bağlıdır. `IsCustomCrashReportingEnabled=TRUE` Microsoft'a gönderimi kapatır; wry bunu ayarlamaz, Tauri `with_environment` ile verilebilir. Yerel döküm yazılmasına etkisi doğrulanmadı.
- Dosya yolları WebView'den alınmaz; dosya seçme penceresini Rust açar.
- Genel dosya sistemi, kabuk ve HTTP yetkisi verilmez. CSP uzak kaynakları engeller. Üretimde geliştirici araçları kapalıdır.

### Pano
- Kopyalama Rust'ta yapılır. `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory=0` ve `CanUploadToCloudClipboard=0` metinle aynı pano oturumunda yazılır. Ayarlanamazsa pano temizlenir ve kopyalama başarısız olur.
- Varsayılan 30 saniye sonra, kilitlenince ve kapanışta temizlenir. İçeriğin bize ait olduğu pano sıra numarasıyla denetlenir; parola bunun için saklanmaz.

## Mobil hazırlığı
- Aynı biçim ve çekirdek kullanılır; 64 MiB mobil cihazda ayrıca ölçülür.
- Tauri 2 Android için Android Studio, SDK ve NDK gerekir. iOS derlemesi yalnızca macOS ve Xcode ile yapılır.
- İlk mobil sürümde kasa, şifreli yedek dosyasıyla elle taşınabilir. Eşitleme ayrı tehdit modeli ve onay ister.

## Aşama kapıları (ikinci inceleme)
**Aşama 2'den önce:**
- Gövde düz metni: kodlama, içerik şema sürümü, alan ve kayıt sınırları, bilinmeyen alan davranışı, geçiş kuralı, şifreli son kayıt zamanı
- Windows dosya değiştirme API'si ve hata kodları
- Argon2 ölçümü biçim dondurulmadan yapılır

**Aşama 3'ten önce:** WebView2 çökme gönderiminin kapatılması ve yerel dökümlerin ele alınması; somut kasa klasörü; kilit, anahtar yazılırken devreye girerse kâğıttaki yeni anahtarın geçersiz olduğunu bildiren metin.

**Aşama 5'ten önce:** geri yüklemede korunan kopyanın adı, sayısı ve ömrü; `.prev` dosyasının akıbeti; anahtar değişikliğinde yerel kopyaları listeleyip silme önerisi.

## Onaylanan kararlar (2026-12-03)
1. Kripto, dosya biçimi ve tehdit modeli
2. Yazdırılabilir kurtarma anahtarı, e-posta/SMS olmadan
3. Yedek, geri yükleme ve anahtar değişikliği akışları
4. Varsayılanlar: en az 12 karakter, 5 dakika otomatik kilit, 30 saniye pano
5. MVP kapsamı
