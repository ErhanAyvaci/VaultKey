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

## Durum (2026-12-05)
- Aşama 0: tamamlandı, kullanıcı onayladı.
- Aşama 1: tamamlandı. Lint, tip kontrolü, 4 test, üretim derlemesi ve Windows'ta açılış denendi.
- Bağımlılık denetimi: npm 0 açık; `cargo audit` 0 açık, 1 uyarı (`chrono` bakımsız, RUSTSEC-2026-0543; `cargo tree` Windows derlemesinde göstermiyor).
- Aşama 2: tamamlandı. 28 Rust testi ve 6 arayüz/biçim testi geçti; biçim v1 donduruldu.
- Aşama 3: kodlandı; kod incelemesi ve fark incelemesi kod tarafında açık engel bırakmadı. Kullanıcı denemeleri geçti. Tasarım iki tur incelendi (PHASE3_DESIGN). 53 Rust testi ve 13 arayüz/yapılandırma testi geçti; üretim derlemesi açıldı.
  - Elle doğrulanan (2026-12-05): WebView2 `--edge-webview-disable-crash-reporting=1` ile, veri klasörü `%LOCALAPPDATA%\app.vaultkey.desktop\EBWebView`, dil `tr-TR`; `crashpad-handler` yine başlar ama veritabanı yereldir, komut satırında yükleme adresi yoktur. VaultKey.exe, HKCU WER dışlama listesine eklenir (kaldırmada silinmez). Kapanışta WebView2 süreci kalmaz.
  - Kullanıcı elle denedi ve geçti dedi (2026-12-05, sentetik parolayla): kasa oluşturma ve anahtar doğrulama, kilitleme ve parolayla açma, kurtarma anahtarıyla açma ve zorunlu yeni parola, 5 dakikalık otomatik kilit ve 30 saniye uyarısı, WebView2 parola kaydetme isteminin çıkmaması.
  - WER çökme testi (2026-12-05): `crash-test` özelliğiyle derlenen ayrı sürüm 4 saniye sonra paniğe düşer (`panic = "abort"`, çıkış `0xC0000409`). Kontrol kopyası (farklı ad, dışlama yok) her iki denemede WER raporu (`AppCrash_…`, Report.wer) ve 1001 olayı üretti; VaultKey (dışlamalı) iki denemede de rapor ve 1001 olayı üretmedi, yalnızca standart 1000 "Application Error" günlük kaydı kaldı. Kontrol raporları silindi. Normal sürümde test kancasının bulunmadığı ikili dosyada denetlendi.
  - Henüz yapılmayan: uyku sonrası kilidin elle denenmesi (birim testi var).
