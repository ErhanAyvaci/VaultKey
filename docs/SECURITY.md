# Güvenlik

Durum: Aşama 2 tamamlandı. Şifreleme çekirdeği yalnızca bellekte çalışır; uygulamaya bağlı değildir ve gerçek parola için kullanılmamalıdır. VaultKey bağımsız denetimden geçmemiştir.

## Geliştirme kuralları
- Testlerde yalnızca uydurma kimlik bilgileri kullanılır.
- Sırlar loglara, hata mesajlarına, URL'lere, `localStorage`'a veya ekran görüntülerine girmez.
- Kripto, kilit, pano ve yedek değişiklikleri kodlamadan önce ve tamamlanmadan önce bağımsız incelenir.
- Her güvenlik hatası için regresyon testi eklenir.
- Her commit öncesi `git diff` sır açısından kontrol edilir.

## Zorunlu testler
Şifreleme gidiş-dönüşü; yanlış parola; başlık, yuva ve gövdede bayt değişikliği; kesik dosya; bilinmeyen sürüm; sınır dışı KDF parametresi; kaydetme/kilitleme yarışı; yarım kalan yazma; başarısız ve eşzamanlı geri yükleme; hareketsizlik kilidi; kilit açma/kilitleme yarışı; eski parola ve kurtarma anahtarının yeni kasada reddi; anahtar değişikliğinin her adımında çökme; bekleyen eski kaydın yeni kasayı ezememesi; pano biçimleri ve temizleme; bilinen test vektörleri (hex olarak).

## Kullanıcıya açıkça söylenecekler
- Kurtarma kapalıysa yalnızca ana parolayı kaybetmek, açıksa ikisini birlikte kaybetmek kasayı açılamaz kılar.
- Kurtarma anahtarı ve kasa dosyasını birlikte ele geçiren kişi kasayı açabilir; ayrı yerlerde saklanmalıdır.
- Parola değişikliği eski yedekleri geçersiz kılmaz.
- Pano temizleme garanti değildir.

## Açık bildirimi
Güvenlik açıklarını herkese açık issue yerine GitHub deposundaki Security sekmesinden özel olarak bildirin. Gerçek parola veya kasa dosyası asla gönderilmemelidir.
