# VaultKey: Ürün Gereksinimleri

Durum: **Kullanıcı onayladı** (2026-12-03)

## Amaç
Kişisel kullanım için, yerel çalışan, güvenliği önceleyen parola yöneticisi. Hesap, telemetri ve bulut yoktur.

## Kararlar
| Konu | Durum |
|---|---|
| İlk platform: Windows masaüstü | Kullanıcı onayladı |
| Mobil: MVP sonrasında gelecek | Kullanıcı istedi; platformu ve zamanı belirlenmedi |
| Kurtarma özelliği olacak | Kullanıcı onayladı |
| Kurtarma yöntemi: isteğe bağlı yazdırılabilir anahtar | Kullanıcı onayladı |
| E-posta/SMS kodu ile kurtarma | Kapsam dışı (bkz. ARCHITECTURE, Kurtarma) |
| Depolama ve şifreleme tasarımı | Kullanıcı onayladı; aşama kapıları geçerli |

## MVP
1. Kasa oluşturma, ana parola belirleme, isteğe bağlı kurtarma anahtarı
2. Kilitleme ve kilit açma, hareketsizlikte otomatik kilit
3. Kayıt ekleme, görüntüleme, düzenleme, silme, arama
4. Alanlar: başlık, kullanıcı adı, parola, web sitesi, notlar, etiketler
5. Parola üretici (uzunluk ve karakter kümeleri)
6. Açık kullanıcı eylemiyle kopyalama, süreli pano temizleme ve uyarı
7. Şifreli yedek ve atomik geri yükleme
8. Klavye ve ekran okuyucuyla kullanılabilen, kilit durumu belirgin Türkçe arayüz

## MVP dışında
Mobil uygulama, bulut eşitleme, tarayıcı eklentisi, otomatik doldurma, paylaşım, passkey, sızıntı takibi, düz metin dışa aktarma, diğer yöneticilerden içe aktarma.

## Başarı ölçütleri
- Yanlış parola veya bozuk dosya mevcut kasayı asla değiştirmez.
- Uygulama ağ bağlantısı kurmadan tüm işlevlerini yerine getirir.
- Kullanıcı, parolayı (kurtarma açıksa kurtarma anahtarıyla birlikte) kaybederse verinin geri gelmeyeceğini kasa oluştururken görür ve onaylar.
