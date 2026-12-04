import { useCallback, useEffect, useRef, useState } from "react";
import { api, listenVaultEvents, type Notice, type Status } from "./api";
import { VaultContext } from "./components";
import { noticeText } from "./notices";
import {
  CreateScreen,
  CreatingScreen,
  NeedsRecoveryScreen,
  OpenScreen,
  RecoveredScreen,
  UnlockScreen,
} from "./screens";

/** Arayüz en çok bu sıklıkta etkinlik bildirir (ms). */
const TOUCH_EVERY = 5000;

const TONES: Record<Status["kind"], string> = {
  no_vault: "tone-create",
  creating: "tone-create",
  locked: "tone-lock",
  needs_recovery: "tone-recovery",
  recovered: "tone-recovery",
  unlocked: "tone-open",
};

export function App() {
  const [status, setStatus] = useState<Status | null>(null);
  const [loadError, setLoadError] = useState(false);
  // Değişince tüm ekran ağacı sıfırlanır: kilitlenince arayüzde durum kalmaz.
  const [epoch, setEpoch] = useState(0);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [warning, setWarning] = useState<number | null>(null);
  const [remaining, setRemaining] = useState<number | null>(null);
  const lastTouch = useRef(0);

  const refresh = useCallback(() => {
    api.status().then(
      (next) => {
        setStatus(next);
        setLoadError(false);
      },
      () => {
        setLoadError(true);
      },
    );
  }, []);

  const reset = useCallback(() => {
    setEpoch((e) => e + 1);
    setWarning(null);
    setRemaining(null);
    refresh();
  }, [refresh]);

  useEffect(() => {
    refresh();
    return listenVaultEvents({
      onLocked: (n) => {
        // Sonuç taşımayan kilit bildirimi önceki sonuç mesajını silmez.
        if (n.flow) setNotice(n);
        reset();
      },
      onLateOutcome: setNotice,
      onWarning: setWarning,
    });
  }, [refresh, reset]);

  const open = status?.kind === "unlocked" || status?.kind === "recovered";

  // Etkinlik bildirimi ve sayaç. Kilit kararı her zaman Rust'tadır.
  useEffect(() => {
    if (!open) return;
    const touch = () => {
      const now = Date.now();
      if (now - lastTouch.current < TOUCH_EVERY) return;
      lastTouch.current = now;
      api.touch().then(
        (seconds) => {
          setRemaining(seconds);
          setWarning(null);
        },
        () => {
          reset();
        },
      );
    };
    lastTouch.current = 0;
    touch();
    const tick = window.setInterval(() => {
      setRemaining((s) => (s === null ? s : Math.max(0, s - 1)));
    }, 1000);
    window.addEventListener("pointerdown", touch);
    window.addEventListener("keydown", touch);
    return () => {
      window.clearInterval(tick);
      window.removeEventListener("pointerdown", touch);
      window.removeEventListener("keydown", touch);
    };
  }, [open, reset]);

  if (!status) {
    return (
      <div className="frame tone-lock">
        <div className="center">
          <p className="lead" role="status">
            {loadError ? "Kasa durumu okunamadı." : "Yükleniyor…"}
          </p>
        </div>
      </div>
    );
  }

  const text = notice ? noticeText(notice) : null;
  const savedAt = status.info
    ? new Date(status.info.savedAt * 1000).toLocaleString("tr-TR")
    : null;

  return (
    <VaultContext.Provider value={{ status, refresh, reset }}>
      <div className={`frame ${TONES[status.kind]}`}>
        <div className="banners">
          <p className="banner dev" role="note">
            Geliştirme sürümü: gerçek parolalarını henüz bu uygulamaya girme.
          </p>
          {!status.errorReportingExcluded && (
            <p className="banner warn" role="alert">
              VaultKey, Windows Hata Raporlama'dan çıkarılamadı. Uygulama
              çökerse bellek dökümü Windows tarafından toplanabilir.
            </p>
          )}
          {text && (
            <div
              className={`banner ${text.tone}`}
              role={text.tone === "warn" ? "alert" : "status"}
            >
              <b>{text.title}</b> {text.body}
              <button
                type="button"
                className="link"
                onClick={() => {
                  setNotice(null);
                }}
              >
                Kapat
              </button>
            </div>
          )}
        </div>
        <Screen
          key={epoch}
          status={status}
          remaining={remaining}
          savedAt={savedAt}
        />
        {warning !== null && open && (
          <div className="toast" role="alert">
            <b>Kasa {warning} saniye içinde kilitlenecek</b>
            <p>Bir süredir işlem yapılmadı.</p>
            <button
              type="button"
              className="btn ghost sm"
              onClick={() => {
                lastTouch.current = 0;
                api.touch().then(
                  (seconds) => {
                    setRemaining(seconds);
                    setWarning(null);
                  },
                  () => {
                    reset();
                  },
                );
              }}
            >
              Açık tut
            </button>
          </div>
        )}
      </div>
    </VaultContext.Provider>
  );
}

function Screen({
  status,
  remaining,
  savedAt,
}: {
  status: Status;
  remaining: number | null;
  savedAt: string | null;
}) {
  switch (status.kind) {
    case "no_vault":
      return <CreateScreen />;
    case "creating":
      return <CreatingScreen />;
    case "locked":
      return <UnlockScreen savedAt={savedAt} />;
    case "needs_recovery":
      return <NeedsRecoveryScreen candidates={status.candidates} />;
    case "recovered":
      return <RecoveredScreen />;
    case "unlocked":
      return <OpenScreen remaining={remaining} />;
  }
}
