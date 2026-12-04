// Kilitlenme mesajları. Kapı 3: mesaj diskteki gerçek sonuca göre seçilir.
import type { Notice } from "./api";

export interface NoticeText {
  tone: "info" | "warn";
  title: string;
  body: string;
}

export function noticeText(notice: Notice): NoticeText | null {
  const { flow, outcome, newRecoveryKey } = notice;
  if (flow === null || outcome === null) return null;
  const oldSecret =
    flow === "recovery" ? "eski kurtarma anahtarı" : "eski parola";
  const newKey = newRecoveryKey
    ? "yeni kurtarma anahtarı"
    : flow === "password_change"
      ? "kurtarma kapatıldı"
      : "";

  if (flow === "create") {
    switch (outcome) {
      case "saved":
        return {
          tone: "info",
          title: "Kasa oluşturuldu ve kilitlendi.",
          body: "Kâğıda yazdığın kurtarma anahtarı bu kasaya aittir.",
        };
      case "not_saved":
        return {
          tone: "warn",
          title: "Kasa oluşturulmadı.",
          body: "Kâğıda yazdığın anahtar hiçbir kasaya ait değil; baştan başla.",
        };
      case "unknown":
        return {
          tone: "warn",
          title: "Kasanın oluşturulup oluşturulmadığı bilinmiyor.",
          body: "Kâğıttaki anahtarı sakla. Uygulama sonucu öğrenince bildirecek.",
        };
    }
  }

  switch (outcome) {
    case "saved":
      return {
        tone: "info",
        title: "Kasa kilitlendi. Değişiklik kaydedildi.",
        body: `Yeni parola geçerli${newKey ? `; ${newKey}` : ""}. ${
          flow === "recovery" || newRecoveryKey
            ? "Eski kurtarma anahtarı artık geçersiz."
            : ""
        }`.trim(),
      };
    case "not_saved":
      return {
        tone: "warn",
        title: "Kasa kilitlendi. Değişiklik kaydedilmedi.",
        body: `${
          newRecoveryKey ? "Yazdığın yeni anahtar geçersiz; " : ""
        }${oldSecret} geçerli.`.replace(/^./, (c) => c.toUpperCase()),
      };
    case "unknown":
      return {
        tone: "warn",
        title: "Değişikliğin kaydedilip kaydedilmediği bilinmiyor.",
        body: `Hem eskiyi hem yeniyi sakla ve kilidi açmayı ikisiyle de dene. Sonuç öğrenilince bildirilecek.`,
      };
  }
}
