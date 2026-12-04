import { useRef, useState } from "react";
import { api, type Candidate, type ShownKey } from "./api";
import {
  ErrorText,
  Icon,
  KeyCard,
  Panel,
  PasswordField,
  Steps,
  StrengthMeter,
  VerifyGroups,
  take,
  useAction,
  useVault,
} from "./components";

/** Yeni parola, tekrarı ve anahtar doğrulaması: oluşturma, kurtarma ve değiştirme ortak akışı. */
type KeyStep =
  | { step: "password" }
  | { step: "key"; shown: ShownKey }
  | { step: "verify"; groups: [number, number, number] };

function NewPasswordForm({
  title,
  lead,
  current,
  extra,
  submitLabel,
  busy,
  error,
  onSubmit,
}: {
  title: string;
  lead: string;
  current?: boolean;
  extra?: React.ReactNode;
  submitLabel: string;
  busy: boolean;
  error: string | null;
  onSubmit: (values: { current: string; next: string; again: string }) => void;
}) {
  const currentRef = useRef<HTMLInputElement>(null);
  const nextRef = useRef<HTMLInputElement>(null);
  const againRef = useRef<HTMLInputElement>(null);
  const [length, setLength] = useState(0);
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        const values = {
          current: take(currentRef),
          next: take(nextRef),
          again: take(againRef),
        };
        setLength(0);
        onSubmit(values);
      }}
    >
      <h1>{title}</h1>
      <p className="lead">{lead}</p>
      {current && (
        <PasswordField
          label="Mevcut ana parola"
          inputRef={currentRef}
          autoFocus
        />
      )}
      <PasswordField
        label="Yeni ana parola"
        inputRef={nextRef}
        autoFocus={!current}
        onLength={setLength}
      />
      <StrengthMeter length={length} />
      <PasswordField label="Ana parola (tekrar)" inputRef={againRef} />
      {extra}
      <ErrorText error={error} />
      <button type="submit" className="btn primary" disabled={busy}>
        {busy ? "Hazırlanıyor…" : submitLabel}
      </button>
    </form>
  );
}

const MISMATCH = "İki parola aynı değil.";

export function CreateScreen() {
  const { refresh } = useVault();
  const { error, setError, busy, run } = useAction();
  const [state, setState] = useState<KeyStep>({ step: "password" });
  const [withRecovery, setWithRecovery] = useState(true);
  const labels = ["Ana parola", "Kurtarma anahtarı", "Doğrulama"];

  const restart = () =>
    run(async () => {
      await api.createCancel();
      setState({ step: "password" });
    });

  if (state.step === "key") {
    return (
      <Panel wide>
        <Steps labels={labels} now={1} />
        <KeyCard
          shown={state.shown}
          onContinue={() => {
            // Anahtar doğrulama ekranında artık tutulmaz.
            setState({ step: "verify", groups: state.shown.groups });
          }}
        />
      </Panel>
    );
  }
  if (state.step === "verify") {
    return (
      <Panel>
        <Steps labels={labels} now={2} />
        <VerifyGroups
          groups={state.groups}
          busy={busy}
          error={error}
          onRestart={() => void restart()}
          onSubmit={(answers) =>
            void run(async () => {
              await api.verifyKey(answers);
              refresh();
            })
          }
        />
      </Panel>
    );
  }
  return (
    <Panel>
      <Steps labels={withRecovery ? labels : labels.slice(0, 1)} now={0} />
      <NewPasswordForm
        title="Ana parolanı belirle"
        lead={
          withRecovery
            ? "Bu parolayı unutursan yalnızca kurtarma anahtarı kasayı açabilir."
            : "Kurtarma anahtarı olmadan bu parolayı unutursan kasa kalıcı olarak açılamaz."
        }
        submitLabel="Devam"
        busy={busy}
        error={error}
        extra={
          <div className="check">
            <input
              id="with-recovery"
              type="checkbox"
              checked={withRecovery}
              onChange={(e) => {
                setWithRecovery(e.currentTarget.checked);
              }}
            />
            <label htmlFor="with-recovery">
              Kurtarma anahtarı oluştur (önerilir)
            </label>
          </div>
        }
        onSubmit={({ next, again }) => {
          if (next !== again) {
            setError(MISMATCH);
            return;
          }
          void run(async () => {
            const shown = await api.createBegin(next, withRecovery);
            if (shown) {
              setState({ step: "key", shown });
            } else {
              await api.verifyKey([]);
              refresh();
            }
          });
        }}
      />
    </Panel>
  );
}

export function CreatingScreen() {
  const { refresh } = useVault();
  const { error, busy, run } = useAction();
  return (
    <Panel>
      <h1>Kasa oluşturma yarıda kaldı</h1>
      <p className="lead">
        Gösterilen kurtarma anahtarı artık görüntülenemez. Baştan başlaman
        gerekiyor; o anahtarı kâğıda yazdıysan geçersiz say.
      </p>
      <ErrorText error={error} />
      <button
        type="button"
        className="btn primary"
        disabled={busy}
        onClick={() =>
          void run(async () => {
            await api.createCancel();
            refresh();
          })
        }
      >
        Baştan başla
      </button>
    </Panel>
  );
}

export function UnlockScreen({ savedAt }: { savedAt: string | null }) {
  const { refresh } = useVault();
  const { error, setError, busy, run } = useAction();
  const [mode, setMode] = useState<"password" | "recovery">("password");
  const ref = useRef<HTMLInputElement>(null);
  const recovery = mode === "recovery";
  return (
    <>
      <Panel>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            const secret = take(ref);
            void run(async () => {
              await (recovery
                ? api.unlockRecovery(secret)
                : api.unlock(secret));
              refresh();
            });
          }}
        >
          <div className={recovery ? "state warn" : "state"}>
            <Icon name={recovery ? "key" : "lock"} />
            Kilitli
          </div>
          <h1>
            {recovery ? "Kurtarma anahtarıyla aç" : "Kasanın kilidini aç"}
          </h1>
          <p className="lead">
            {recovery
              ? "Açtıktan sonra yeni bir ana parola ve yeni bir kurtarma anahtarı belirlemen gerekecek."
              : "Ana parolan bu bilgisayardan hiçbir yere gönderilmez."}
          </p>
          <PasswordField
            key={mode}
            label={recovery ? "Kurtarma anahtarı" : "Ana parola"}
            inputRef={ref}
            autoFocus
          />
          <ErrorText error={error} />
          <button type="submit" className="btn primary" disabled={busy}>
            {busy ? "Açılıyor…" : "Kilidi aç"}
          </button>
          <div className="row">
            <button
              type="button"
              className="link"
              onClick={() => {
                setError(null);
                setMode(recovery ? "password" : "recovery");
              }}
            >
              {recovery ? "Ana parolayla aç" : "Kurtarma anahtarıyla aç"}
            </button>
          </div>
        </form>
      </Panel>
      {savedAt && (
        <div className="foot">
          <span>Yerel kasa · son kayıt {savedAt}</span>
        </div>
      )}
    </>
  );
}

export function RecoveredScreen() {
  const { refresh } = useVault();
  const { error, setError, busy, run } = useAction();
  const [state, setState] = useState<KeyStep>({ step: "password" });
  const labels = ["Yeni parola", "Yeni anahtar", "Doğrulama"];
  if (state.step === "key") {
    return (
      <Panel wide>
        <Steps labels={labels} now={1} />
        <KeyCard
          shown={state.shown}
          onContinue={() => {
            setState({ step: "verify", groups: state.shown.groups });
          }}
        />
      </Panel>
    );
  }
  if (state.step === "verify") {
    return (
      <Panel>
        <Steps labels={labels} now={2} />
        <VerifyGroups
          groups={state.groups}
          busy={busy}
          error={error}
          onRestart={() => {
            setState({ step: "password" });
          }}
          onSubmit={(answers) =>
            void run(async () => {
              await api.verifyKey(answers);
              refresh();
            })
          }
        />
      </Panel>
    );
  }
  return (
    <Panel>
      <Steps labels={labels} now={0} />
      <NewPasswordForm
        title="Yeni ana parola belirle"
        lead="Kasa kurtarma anahtarıyla açıldı. Devam etmek için yeni bir parola ve yeni bir kurtarma anahtarı gerekiyor; eski anahtar geçersiz olacak."
        submitLabel="Devam"
        busy={busy}
        error={error}
        onSubmit={({ next, again }) => {
          if (next !== again) {
            setError(MISMATCH);
            return;
          }
          void run(async () => {
            setState({
              step: "key",
              shown: await api.recoveryRekeyBegin(next),
            });
          });
        }}
      />
    </Panel>
  );
}

export function NeedsRecoveryScreen({
  candidates,
}: {
  candidates: Candidate[];
}) {
  const { refresh } = useVault();
  const { error, busy, run } = useAction();
  const [chosen, setChosen] = useState<Candidate["kind"]>(
    candidates[0]?.kind ?? "prev",
  );
  const [mode, setMode] = useState<"password" | "recovery">("password");
  const ref = useRef<HTMLInputElement>(null);
  return (
    <Panel wide>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          const secret = take(ref);
          void run(async () => {
            await api.recoverCandidate(
              chosen,
              mode === "password"
                ? { password: secret }
                : { recoveryKey: secret },
            );
            refresh();
          });
        }}
      >
        <div className="state warn">
          <Icon name="key" />
          Kurtarma gerekiyor
        </div>
        <h1>Kasa dosyası açılamıyor</h1>
        <p className="lead">
          Asıl kasa dosyası eksik veya bozuk. Aşağıdaki kopyalardan biri geri
          getirilebilir. Bozuk dosya silinmez, yanında saklanır.
        </p>
        <fieldset className="choices">
          <legend>Geri getirilecek kopya</legend>
          {candidates.map((c) => (
            <label key={c.kind} className="choice">
              <input
                type="radio"
                name="candidate"
                checked={chosen === c.kind}
                onChange={() => {
                  setChosen(c.kind);
                }}
              />
              {c.kind === "tmp"
                ? "Son kaydedilmeye çalışılan sürüm"
                : "Bir önceki sürüm"}{" "}
              <small>(revizyon {c.revision})</small>
            </label>
          ))}
        </fieldset>
        <PasswordField
          key={mode}
          label={mode === "password" ? "Ana parola" : "Kurtarma anahtarı"}
          inputRef={ref}
        />
        <ErrorText error={error} />
        <button type="submit" className="btn primary" disabled={busy}>
          {busy ? "Deneniyor…" : "Kopyayı geri getir"}
        </button>
        <div className="row">
          <button
            type="button"
            className="link"
            onClick={() => {
              setMode(mode === "password" ? "recovery" : "password");
            }}
          >
            {mode === "password"
              ? "Kurtarma anahtarıyla dene"
              : "Ana parolayla dene"}
          </button>
        </div>
      </form>
    </Panel>
  );
}

function ChangePassword({
  hasRecovery,
  onClose,
}: {
  hasRecovery: boolean;
  onClose: () => void;
}) {
  const { refresh } = useVault();
  const { error, setError, busy, run } = useAction();
  const [state, setState] = useState<KeyStep>({ step: "password" });
  const [newKey, setNewKey] = useState(hasRecovery);
  const [done, setDone] = useState<string | null>(null);

  const finish = (answers: string[]) =>
    run(async () => {
      const prevRemoved = await api.verifyKey(answers);
      setDone(
        prevRemoved
          ? "Ana parola değişti."
          : "Ana parola değişti, ancak eski parolayla açılabilen yerel yedek kopya (kasa.vkey.prev) silinemedi.",
      );
      refresh();
    });

  if (done) {
    return (
      <div className="sheet">
        <p role="status">{done}</p>
        <button type="button" className="btn ghost" onClick={onClose}>
          Kapat
        </button>
      </div>
    );
  }
  if (state.step === "key") {
    return (
      <div className="sheet">
        <KeyCard
          shown={state.shown}
          onContinue={() => {
            setState({ step: "verify", groups: state.shown.groups });
          }}
        />
      </div>
    );
  }
  if (state.step === "verify") {
    return (
      <div className="sheet">
        <VerifyGroups
          groups={state.groups}
          busy={busy}
          error={error}
          onRestart={() => {
            setState({ step: "password" });
          }}
          onSubmit={(answers) => void finish(answers)}
        />
      </div>
    );
  }
  return (
    <div className="sheet">
      <NewPasswordForm
        title="Ana parolayı değiştir"
        lead="Eski parola ve eski kurtarma anahtarı, değişiklik kaydedilince geçersiz olur."
        current
        submitLabel={newKey ? "Devam" : "Değiştir"}
        busy={busy}
        error={error}
        extra={
          <div className="check">
            <input
              id="new-key"
              type="checkbox"
              checked={newKey}
              onChange={(e) => {
                setNewKey(e.currentTarget.checked);
              }}
            />
            <label htmlFor="new-key">
              Yeni kurtarma anahtarı oluştur
              {!newKey && " (kapalıysa kasada kurtarma anahtarı olmaz)"}
            </label>
          </div>
        }
        onSubmit={({ current, next, again }) => {
          if (next !== again) {
            setError(MISMATCH);
            return;
          }
          void run(async () => {
            const shown = await api.changePasswordBegin(current, next, newKey);
            if (shown) setState({ step: "key", shown });
            else await finish([]);
          });
        }}
      />
      <div className="row">
        <button type="button" className="link" onClick={onClose}>
          Vazgeç
        </button>
      </div>
    </div>
  );
}

export function OpenScreen({ remaining }: { remaining: number | null }) {
  const { status, reset } = useVault();
  const [changing, setChanging] = useState(false);
  const info = status.info;
  return (
    <div className="app">
      <nav className="side" aria-label="Kasa">
        <span className="side-item on">
          Tüm kayıtlar <small>0</small>
        </span>
        <h2>Etiketler</h2>
        <span className="side-item faint">Henüz etiket yok</span>
        <button
          type="button"
          className="side-item"
          onClick={() => {
            setChanging(true);
          }}
        >
          Ana parolayı değiştir
        </button>
        <div className="bottom">
          Kurtarma anahtarı: {info?.hasRecovery ? "açık" : "kapalı"}
          <br />
          Biçim v1 · yerel
        </div>
      </nav>
      <div className="main">
        <div className="top">
          <div className="search disabled" aria-disabled="true">
            <Icon name="search" />
            Kayıtlarda ara
          </div>
          {remaining !== null && (
            <span className="timer">
              <Icon name="clock" />
              {formatSeconds(remaining)} sonra kilitlenir
            </span>
          )}
          <button
            type="button"
            className="btn ghost sm"
            onClick={() => {
              void api.lock().finally(reset);
            }}
          >
            <Icon name="lock" />
            Kilitle
          </button>
        </div>
        {info?.newerCopy && (
          <p className="notice inline" role="status">
            Kaydedilmemiş, daha yeni bir kasa kopyası bulundu (kasa.vkey.tmp).
            Silinmedi; geri getirme Aşama 5'te eklenecek.
          </p>
        )}
        {changing ? (
          <ChangePassword
            hasRecovery={info?.hasRecovery ?? false}
            onClose={() => {
              setChanging(false);
            }}
          />
        ) : (
          <div className="empty">
            <div>
              <svg aria-hidden="true" viewBox="0 0 24 24" className="glyph">
                <rect x="4" y="11" width="16" height="10" rx="2" />
                <path d="M8 11V7a4 4 0 0 1 7.5-2" />
              </svg>
              <h2>Kasan hazır ve boş</h2>
              <p>
                Parolalar yalnızca bu bilgisayarda, şifreli olarak saklanır.
                Kayıt ekleme bir sonraki sürümde gelecek.
              </p>
              <button type="button" className="btn ghost" disabled>
                <Icon name="plus" />
                Kayıt ekle
              </button>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

export function formatSeconds(total: number): string {
  const minutes = Math.floor(total / 60);
  const seconds = total % 60;
  return `${String(minutes)}:${String(seconds).padStart(2, "0")}`;
}
