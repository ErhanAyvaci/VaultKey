# Aşama 3 Tasarım Eki

Durum: **İncelendi; iki turun bulguları işlendi (2026-12-05).** ARCHITECTURE.md "Aşama 3'ten önce" kapılarını kapatır ve Aşama 3'ün nasıl kodlanacağını tanımlar.

## Kapsam
Kasa dosyası okuma/yazma, oturum ve kilit, otomatik kilit, tek örnek kilidi, Tauri komutları ve şu ekranlar: kasa oluşturma (parola, kurtarma anahtarı, doğrulama), kilit açma, kurtarma ile açma ve zorunlu anahtar değişikliği, açık kasa (boş görünüm), parola değiştirme, otomatik kilit uyarısı, eksik kasa dosyasını kurtarma. Görsel tasarım: `docs/design/mockup.html`. Kayıt ekleme Aşama 4, pano, yedek ve kasa konumu seçimi Aşama 5'tedir.

## Kapı 1: Çökme dökümleri
**Bulgular (2026-12-05, bu bilgisayarda):**
- Gizli modda da WebView2 `crashpad-handler` süreci çalışır.
- `--disable-breakpad --disable-crash-reporter` argümanları WebView2'ye ulaşır, ancak `crashpad-handler` yine başlar. Bu yol işe yaramaz.
- `IsCustomCrashReportingEnabled = TRUE` Microsoft'a gönderimi kapatır (Microsoft belgesi). wry bu ayarı vermez; `webview2-com` 0.39.1 seçenek nesnesi ve `ICoreWebView2Environment11::FailureReportFolderPath` destekler.

**WebView2 ortamı (`src-tauri/src/win_platform.rs`):**
1. Ana pencere yapılandırmadan değil, `setup` içinde ana iş parçacığında koddan oluşturulur. Ortam `CreateCoreWebView2EnvironmentWithOptions` ile kurulur; tamamlanma, aynı iş parçacığında `webview2_com::wait_with_pump` ile beklenir. Ortam wry'den önce kurulduğu için COM bu iş parçacığında `CoInitializeEx` (tek iş parçacıklı daire) ile başlatılır; başlatılmazsa kurulum `0x800401F0` ile başarısız olur (denendi).
2. Seçenekler: `IsCustomCrashReportingEnabled = TRUE`, veri klasörü açıkça `%LOCALAPPDATA%\app.vaultkey.desktop` (WebView2 altına kendisi `EBWebView` ekler; Tauri ile aynı yer), `ExclusiveUserDataFolderAccess = TRUE`, wry'nin varsayılan argümanları (`--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection`), tarayıcı eklentileri kapalı, dil Türkçe. Pencere ayarları (gizli mod, otomatik doldurma, geliştirici araçları, sürükle-bırak) koddan aynen verilir.
3. Ortam kurulamazsa uygulama hata mesajıyla kapanır; raporlamalı varsayılan ortama düşmez.
4. Döküm klasörü sabit yazılmaz, `FailureReportFolderPath` ile alınır. İçeriği açılışta, kapanışta ve `ProcessFailed` olayında silinir. `ProcessFailed` olayında kasa ayrıca kilitlenir. Bu en iyi çabadır; çökme anında yazılan döküm bir sonraki silmeye kadar diskte kalır.

**Ana süreç (VaultKey.exe):** DEK ve düz metin Rust sürecindedir.
- Başlangıçta `WerAddExcludedApplication` (geçerli kullanıcı) ile Windows Hata Raporlama'dan çıkarılır. Başarısızsa uygulama açılır ama arayüzde kalıcı uyarı gösterilir, çünkü `panic = "abort"` Windows'ta doğrudan WER'e gider. Bu kayıt (HKCU) kaldırmada silinmez; bu belgelenir. Bilerek tetiklenen çökmeyle WER arşivinin boş kaldığı elle doğrulanır.
- Release derlemesinde `panic = "abort"`: panik, yığın açma sırasında sır içeren verileri gezmeden süreci sonlandırır.

**`unsafe` istisnası:** Çalışma alanı kuralı `forbid` yerine `deny` olur. `vaultkey-core/src/lib.rs` kendi içinde `#![forbid(unsafe_code)]` taşır. Yalnızca `win_platform.rs` `#[allow(unsafe_code)]` alır; istisna iki API'yi kapsar (WebView2 ortam seçenekleri ve `WerAddExcludedApplication`); her blok `// SAFETY:` açıklaması taşır. Tek yeni bağımlılık: `webview2-com` ve `windows` (Tauri'nin kullandığı 0.62 sürümü, `Win32_System_ErrorReporting` özelliği).

**Çökme testi:** `cargo build --release -p vaultkey --features "crash-test tauri/custom-protocol" --target-dir target/crash-test`; `VAULTKEY_CRASH_TEST=panic` dışlamalı, `=control` dışlamasız çöker (kontrol için kopyayı farklı adla çalıştır). Sonuç ROADMAP'te.

**Doğrulama:** Açılan uygulamada ortam seçeneği, döküm klasörü yolu ve `crashpad-handler` elle denetlenir, sonuç ROADMAP'e yazılır. Microsoft'a gönderimin kapandığı dışarıdan doğrulanamaz.

## Kapı 2: Kasa klasörü
- Tauri kaldırıcısı, kullanıcı "uygulama verilerini sil" seçerse `%APPDATA%\app.vaultkey.desktop` ve `%LOCALAPPDATA%\app.vaultkey.desktop` klasörlerini siler (Tauri 2.13 CLI içindeki NSIS betiğinden doğrulandı).
- Varsayılan kasa: `%LOCALAPPDATA%\VaultKey\kasa.vkey`. Bu klasör kaldırıcının listesinde değildir; dolaşan profil ve OneDrive klasör taşıma (Belgeler, Masaüstü) kapsamında değildir.
- Klasör yoksa oluşturulur (Windows varsayılan devralma: kullanıcı, SYSTEM, Yöneticiler).

## Kapı 3: Kurtarma anahtarı ve kilit
- Kasa oluşturma sırasında henüz kasa yoktur; uygulama kapatılırsa veya 15 dakika işlem olmazsa bekleyen kasa silinir ve kullanıcı baştan başlar. Kâğıda yazılmış anahtar hiçbir kasaya ait olmaz; ekran bunu söyler.
- Anahtar değişikliğinin **yazması başladıysa** kilit, yazma bitene kadar en çok 10 saniye bekler; kuşak yine hemen artar. Arayüzdeki mesaj diskteki gerçek sonuca göre seçilir:
  - Yazıldıysa: "Kasa kilitlendi. Yeni parola ve yeni kurtarma anahtarı geçerli; eski anahtar artık geçersiz."
  - Yazılmadıysa: "Kasa kilitlendi. Değişiklik kaydedilmedi; yazdığın yeni anahtar geçersiz, eski parola ve eski anahtar geçerli."
  - Sonuç bilinemiyorsa (10 saniye aşıldı): "Değişikliğin kaydedilip kaydedilmediği bilinmiyor. Hem eski hem yeni anahtarı sakla ve kilidi açmayı ikisiyle de dene." Yazma sonradan biterse sonuç ayrı bir olayla bildirilir ve mesaj güncellenir.
  - Metinler akışa göre uyarlanır: kurtarma akışında "eski parola" yerine "eski kurtarma anahtarı" denir; `disable` seçildiyse yeni anahtar yerine "kurtarma kapatıldı" denir.
- Doğrulamada 14 gruptan 3'ünü Rust rastgele seçer. Anahtar, doğrulama ekranına geçince arayüzden silinir.

## Dosya katmanı (`src-tauri/src/store.rs`)
PHASE2_DESIGN "Dosya değiştirme" sırası uygulanır. Ek kararlar:
- **Tek yazıcı:** süreç içinde tek yazma kilidi. Süreçler arası: `kasa.vkey.lock` üzerinde `File::try_lock`, uygulama açıkken tutulur; alınamazsa "VaultKey zaten açık" denir.
- **Okuma:** en çok `MAX_FILE_LEN` + 1 bayt okunur; aşan dosya reddedilir. Doğrulama için açılan tanıtıcılar taşımadan önce kapatılır.
- **Yeni kasa (`base = None`):** `.tmp` yazılır, `sync_all`, yeniden okunup özet denetlenir, sonra `fs::hard_link(.tmp, asıl)` ile bağlanır (hedef varsa başarısız olur, üzerine yazılmaz) ve `.tmp` silinir.
- **Var olan kasa:** diskteki dosyanın özeti `base` ile karşılaştırılır; `.prev.tmp` yazılır, doğrulanır, `.prev` üzerine taşınır; `.tmp` yazılır, doğrulanır; asıl dosyanın özeti yeniden denetlenip `.tmp` asıl ad üzerine taşınır. Hata kodları 5, 32, 33 için toplam en çok 2 saniye yeniden denenir, her denemeden önce özet yeniden denetlenir.
- **Kalıntı `.tmp` (yazma sırasında):** bu sürecin taşıyamadığı son `.tmp`'nin özeti tutulur; eşleşen `.tmp`'nin kaynağı bilindiği için silinir. Kaynağı bilinmeyen `.tmp` silinmeden önce içeriği denetlenir. Aynı kasa kimliğine ve asıl dosyadan yüksek revizyona sahip geçerli biçimli `.tmp` silinmez; işlem durur ve açılış kurtarması önerilir. Aksi halde silinip bir kez yeniden denenir.
- **Anahtar değişikliğinden sonra:** `.prev` silinir; sonuç arayüze bildirilir.
- **Başarılı kilit açmada:** asıl dosyadan yüksek revizyonlu, aynı kimlikli `.tmp` varsa silinmez, kullanıcıya "daha yeni kaydedilmemiş bir kopya bulundu" diye önerilir. Diğer `.tmp` ve `.prev.tmp` silinir. `.prev` yalnızca anahtar yuvaları asıl dosyadan farklıysa silinir.
- **Açılış kurtarması:** adaylar (`.tmp`, `.prev`) yalnızca asıl dosya yoksa veya yapısı ya da gövdesi bozuksa sunulur; yanlış parola bu duruma girmez. Değiştirmeden önce aynı sır asıl dosyada denenir; asıl dosya açılıyorsa o kullanılır. Adaylar en yüksek revizyondan başlayarak sunulur. Aday tamamen çözülürse `hard_link` ile asıl ada yazılır. Asıl ad varsa önce var olanı ezmeyen `kasa.vkey.broken-N` adıyla saklanır, silinmez. `.broken` kopyaları eski parolayla açılabilir; Aşama 5'teki yerel kopyalar listesine girer. Hiçbir durumda boş kasa önerilmez.
- Kimlik ve revizyon başlıktan okunur; bunlar kimlik doğrulaması yapılmadan yalnızca aday sıralamak için kullanılır, karar her zaman tam çözme sonrasıdır.

## Oturum ve kilit (`src-tauri/src/session.rs`)
- Durum: `Locked`, `Creating`, `Unlocked(Session)`, `Recovered(RecoveredVault)`. Ayrıca en çok bir uçuştaki yazma: `inflight: Option<(digest, PendingCommit)>`.
- **Tek yazma:** yazma sürerken yeni `prepare` "kaydediliyor" hatasıyla reddedilir. `commit` yalnızca yazılan `WriteJob.digest` uçuştaki kayıtla eşleşiyorsa yapılır.
- **Kuşak sayacı** (`AtomicU64`): her kilitlemede mutex beklenmeden artırılır. Uzun işlemler başlangıçtaki kuşağı kaydeder; sonuçlarını yalnızca kuşak değişmediyse uygular.
- **KDF sırası:** Argon2 kullanan işlemler (oluşturma, açma, anahtar değişikliği) tek bir `Mutex` ile sırayla çalışır; aynı anda iki 128 MiB türetme yapılmaz.
- **Kilitleme:** kuşak artırılır; anahtar değişikliği yazması uçuştaysa en çok 10 saniye beklenir (Kapı 3); durum `Locked` yapılır; `Session`, uçuştaki `PendingCommit`, bekleyen kasa ve kurtarma anahtarı düşürülür. Arayüze `locked` olayı (sonuç mesajıyla) gönderilir.
- **Otomatik kilit:** Rust zamanlayıcısı saniyede bir denetler. Hem tekdüze saat (`Instant`) hem duvar saati (`SystemTime`) tutulur; ikisinden biri süreyi aşarsa kilitlenir. Duvar saati geri giderse fark sıfır sayılır. Arayüz, kullanıcı etkinliğinde en çok 5 saniyede bir `touch` gönderir; arayüz yanıt vermese de Rust kilitler. Varsayılan 5 dakika, uyarı son 30 saniyede.
- Uykudan uyanma ve Windows oturum kilidi olayları bu aşamada dinlenmez; uyanınca ilk denetimde duvar saati süreyi aştığı için kilitlenir. Win+L ile kilitlemede kasa ancak süre dolunca kilitlenir. ARCHITECTURE bu sınırla güncellenir.
- Pencere kapatılınca süreç sonlanmadan önce kilitlenir. Yeni anahtar yazılıyorsa kapanış en çok 10 saniye bekler (sonucu kaybetmemek için). Bu bekleme ana iş parçacığında olur; pencere o sürede "yanıt vermiyor" görünebilir. Kilitlenme yoktur (yazıcı ve bildirim ana iş parçacığına bağlı değildir) ve veri riski yoktur; nadir olduğu için kabul edildi.
- Parola değiştirme yeniden başlatılırsa önceki, henüz doğrulanmamış anahtar düşürülür (arayüz zaten yeni akışa geçer; kabul edildi).
- **Komutların iş parçacığı:** Tauri'de `async` olmayan komutlar ana iş parçacığında çalışır. Argon2 ve dosya yazan her komut `spawn_blocking` ile ana iş parçacığı dışında çalışır; yalnızca `touch` ve `create_cancel` ana iş parçacığında kalır.
- **Hazırlık sırasında kilit:** Parola değiştirme ve kurtarma hazırlığında (Argon2) açık oturum `Preparing` durumuyla `inner` dışına alınır. Kilit beklemeden tamamlanır; hazırlık bitince oturum, kuşak değiştiyse düşürülür. Bilinen sınır: hazırlık süresince (en çok birkaç saniye) oturum o iş parçacığının belleğinde kalır; Argon2 yarıda kesilemez.
- **Gösterilmiş ama yazılmamış anahtar:** doğrulama beklerken kilitlenirse (oluşturmada 15 dakika zaman aşımı dahil) `NotSaved` bildirilir: "kâğıttaki anahtar geçersiz". Zaten kilitliyken gelen ikinci kilit bildirim göndermez.

## Tauri komutları
Uygulama komutları `tauri_build::AppManifest` ile izinli listeye alınır; `capabilities/main.json` yalnızca bunları ve `core:event:allow-listen`, `core:event:allow-unlisten` izinlerini verir. Her girdi Rust'ta doğrulanır; parola ve anahtar dizeleri en çok 1024 bayt, grup değerleri 4 karakter.

| Komut | Girdi | Çıktı |
|---|---|---|
| `status` | — | `no_vault`, `needs_recovery` (aday listesi: tür, revizyon), `locked`, `creating`, `unlocked`, `recovered`. Yalnızca açıkken: revizyon, son kayıt, kurtarma açık mı, daha yeni kopya bulundu mu |
| `create_begin` | parola, kurtarma istiyor mu | kurtarma anahtarı ve doğrulanacak 3 grup numarası (istenmişse) |
| `create_cancel` | — | — |
| `unlock` | parola | durum |
| `unlock_recovery` | kurtarma anahtarı | durum (`recovered`) |
| `recover_candidate` | aday türü, parola veya kurtarma anahtarı | durum |
| `recovery_rekey_begin` | yeni parola | yeni kurtarma anahtarı, 3 grup numarası |
| `change_password_begin` | mevcut parola, yeni parola, kurtarma: `replace` veya `disable` | yeni kurtarma anahtarı ve grup numaraları (`replace` ise) |
| `verify_key` | 3 grup değeri (kurtarma anahtarı yoksa boş) | `.prev` silme sonucu. Oluşturma, parola değiştirme ve kurtarma akışları için ortaktır; hangi akışın beklediğini oturum durumu belirler |
| `lock` | — | — |
| `touch` | — | kalan süre |

- Her komut kilitliyken `Locked` hatası dönebilir; arayüz bu hatada da tüm durumu sıfırlar.
- Kayıt içerikleri bu aşamada döndürülmez.

## Sonraki aşamaya kapı
- **Aşama 4'ten önce:** kasa açıkken bulunan daha yeni `.tmp` kopyası için kullanıcı onaylı "kopyayı getir" veya "yok say ve sil" eylemi eklenir. Aksi halde kayıt komutları gelince her kayıt `NewerCopyFound` ile durur.

## Arayüz sınırı
- Parola alanları kontrollü bileşen değildir; değer yalnızca gönderimde okunur ve gönderimden hemen sonra alan boşaltılır. React durumunda parola tutulmaz.
- Kurtarma anahtarı yalnızca gösterim ekranının durumunda tutulur; doğrulamaya geçince ve kilitlenince silinir.
- Arayüzdeki `maxLength=1024` UTF-16 birimi sayar, Rust bayt sayar; Türkçe karakterli uzun girdide "çok uzun" hatası Rust'tan gelir (kabul edildi).
- Bilinen sınır: parola ve anahtarın JavaScript dizeleri ve IPC JSON tamponları (WebView ve Tauri tarafında) güvenilir biçimde silinemez.
- `locked` olayında veya `Locked` hatasında tüm bileşen ağacı sıfırlanır (ana bileşenin `key` değeri değişir).
- Yazdırma: `window.print()`; yazdırma görünümünde yalnızca anahtar, tarih ve uyarı görünür. Yazdırma kuyruğu ve PDF kopyası riski ekranda belirtilir.
- Animasyon: arka plan katmanı yalnızca `transform` ile döner; `prefers-reduced-motion` ile durur.

## Testler
- `store.rs` (geçici klasör): yeni kasa; yeni kasada hedefin sonradan belirmesi; özet uyuşmazlığı; eski ve daha yeni kalıntı `.tmp`; `.prev` korunması ve silinmesi; aday sıralama ve kurtarma; aşırı büyük dosya; kilit dosyası.
- `session.rs`: kilit sırasında biten Argon2 sonucunun atılması; anahtar değişikliği yazarken kilit (yazıldı ve yazılmadı); iki eşzamanlı kayıt; paralel `unlock`; otomatik kilit (sahte saat, saat geri alma, uyku sıçraması); yanlış doğrulama grupları; oluşturmanın iptali; 1024 baytı aşan girdi.
- Yapılandırma testi: komut izin listesi ve olay izinleri.
- Arayüz (Vitest): ekran geçişleri, kilit olayında ve `Locked` hatasında sıfırlama, parola alanının gönderimde boşaltılması, erişilebilirlik etiketleri.
- Elle: uçtan uca akış; döküm klasörünün API'den okunan yolu; `crashpad-handler`; WebView2 parola kaydetme isteminin çıkmaması; uyku sonrası kilit.
