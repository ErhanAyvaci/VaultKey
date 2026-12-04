// Ortak parçalar. Parola alanları kontrolsüzdür: değer React durumunda tutulmaz,
// yalnızca gönderimde okunur ve hemen silinir.
import {
  createContext,
  useContext,
  useId,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import { toVaultError, type ShownKey, type Status } from "./api";

export interface VaultContextValue {
  status: Status;
  /** Durumu yeniden okur. */
  refresh: () => void;
  /** Tüm ekran ağacını sıfırlar (kilitlenince). */
  reset: () => void;
}

export const VaultContext = createContext<VaultContextValue | null>(null);

export function useVault(): VaultContextValue {
  const value = useContext(VaultContext);
  if (!value) throw new Error("VaultContext yok.");
  return value;
}

/** Komut çalıştırır; `locked` hatasında ağacı sıfırlar, diğerlerini gösterir. */
export function useAction() {
  const { reset } = useVault();
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  async function run(action: () => Promise<void>) {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (raw) {
      const err = toVaultError(raw);
      if (err.code === "locked") reset();
      else setError(err.message);
    } finally {
      setBusy(false);
    }
  }
  return { error, setError, busy, run };
}

/** Alanın değerini alır ve alanı hemen boşaltır. */
export function take(ref: RefObject<HTMLInputElement | null>): string {
  const input = ref.current;
  if (!input) return "";
  const value = input.value;
  input.value = "";
  return value;
}

export function charCount(text: string): number {
  return Array.from(text).length;
}

export function Icon({ name }: { name: IconName }) {
  return (
    <svg aria-hidden="true" viewBox="0 0 24 24" className="icon">
      {ICONS[name]}
    </svg>
  );
}

type IconName = keyof typeof ICONS;

const ICONS = {
  lock: (
    <>
      <rect x="4" y="11" width="16" height="10" rx="2" />
      <path d="M8 11V7a4 4 0 0 1 8 0v4" />
    </>
  ),
  unlock: (
    <>
      <rect x="4" y="11" width="16" height="10" rx="2" />
      <path d="M8 11V7a4 4 0 0 1 7.5-2" />
    </>
  ),
  eye: (
    <>
      <path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z" />
      <circle cx="12" cy="12" r="3" />
    </>
  ),
  eyeOff: (
    <>
      <path d="M3 3l18 18M10.6 5.1A10 10 0 0 1 12 5c6.5 0 10 7 10 7a17 17 0 0 1-3 3.9M6.6 6.6C3.8 8.4 2 12 2 12s3.5 7 10 7a9.7 9.7 0 0 0 5.4-1.6" />
      <path d="M9.9 9.9a3 3 0 0 0 4.2 4.2" />
    </>
  ),
  check: <path d="M5 12l5 5L20 7" />,
  key: (
    <>
      <circle cx="8" cy="15" r="4" />
      <path d="M11 12l9-9M17 6l3 3M15 8l2 2" />
    </>
  ),
  printer: (
    <>
      <path d="M6 9V3h12v6M6 18H4a2 2 0 0 1-2-2v-5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v5a2 2 0 0 1-2 2h-2" />
      <rect x="6" y="14" width="12" height="7" />
    </>
  ),
  search: (
    <>
      <circle cx="11" cy="11" r="7" />
      <path d="M20 20l-3.5-3.5" />
    </>
  ),
  clock: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 7v5l3 2" />
    </>
  ),
  plus: <path d="M12 5v14M5 12h14" />,
} as const;

export function PasswordField({
  label,
  inputRef,
  autoFocus = false,
  onLength,
  hint,
}: {
  label: string;
  inputRef: RefObject<HTMLInputElement | null>;
  autoFocus?: boolean;
  /** Yalnızca uzunluk bildirilir; parola durumda tutulmaz. */
  onLength?: (length: number) => void;
  hint?: string;
}) {
  const id = useId();
  const [visible, setVisible] = useState(false);
  return (
    <div className="mb-4">
      <label htmlFor={id}>{label}</label>
      <div className="field">
        <input
          id={id}
          ref={inputRef}
          type={visible ? "text" : "password"}
          autoComplete="off"
          autoCorrect="off"
          autoCapitalize="off"
          spellCheck={false}
          autoFocus={autoFocus}
          maxLength={1024}
          aria-describedby={hint ? `${id}-hint` : undefined}
          onInput={
            onLength
              ? (e) => {
                  onLength(charCount(e.currentTarget.value));
                }
              : undefined
          }
        />
        <button
          type="button"
          className="icon-btn"
          aria-label={visible ? "Parolayı gizle" : "Parolayı göster"}
          aria-pressed={visible}
          onClick={() => {
            setVisible((v) => !v);
          }}
        >
          <Icon name={visible ? "eyeOff" : "eye"} />
        </button>
      </div>
      {hint && (
        <p id={`${id}-hint`} className="hint">
          {hint}
        </p>
      )}
    </div>
  );
}

const STRENGTH = ["Çok kısa", "Kabul edilir", "İyi", "Güçlü"] as const;

/** Yalnızca uzunluğa bakar; yaygın parola denetimi Rust tarafındadır. */
export function StrengthMeter({ length }: { length: number }) {
  const level = length < 12 ? 0 : length < 16 ? 1 : length < 20 ? 2 : 3;
  return (
    <div className="mb-4">
      <div className="meter" aria-hidden="true">
        {[0, 1, 2, 3].map((i) => (
          <span key={i} className={length > 0 && i <= level ? "on" : ""} />
        ))}
      </div>
      <p className="hint" aria-live="polite">
        Güç: <b>{length === 0 ? "—" : STRENGTH[level]}</b> · birkaç kelimeden
        oluşan uzun bir cümle daha da güçlü olur.
      </p>
      <ul className="checks">
        <li className={length >= 12 ? "ok" : ""}>
          <Icon name="check" />
          En az 12 karakter
        </li>
        <li>
          <Icon name="check" />
          Yaygın veya tekrarlı bir parola olmamalı (kaydederken denetlenir)
        </li>
      </ul>
    </div>
  );
}

export function ErrorText({ error }: { error: string | null }) {
  if (!error) return null;
  return (
    <p role="alert" className="error">
      {error}
    </p>
  );
}

export function Steps({ labels, now }: { labels: string[]; now: number }) {
  return (
    <ol className="steps" aria-label="Adımlar">
      {labels.map((label, i) => (
        <li
          key={label}
          className={i < now ? "done" : i === now ? "now" : ""}
          aria-current={i === now ? "step" : undefined}
        >
          {i + 1} {label}
        </li>
      ))}
    </ol>
  );
}

export function Panel({
  wide = false,
  children,
}: {
  wide?: boolean;
  children: ReactNode;
}) {
  return (
    <div className="center">
      <div className={wide ? "panel wide" : "panel"}>{children}</div>
    </div>
  );
}

/** Kurtarma anahtarı: 14 grup, yazdırılabilir. */
export function KeyCard({
  shown,
  onContinue,
}: {
  shown: ShownKey;
  onContinue: () => void;
}) {
  const [saved, setSaved] = useState(false);
  const groups = shown.key.split("-");
  const checkId = useId();
  return (
    <>
      <div className="state warn">
        <Icon name="key" />
        Yalnızca bir kez gösterilir
      </div>
      <h1>Kurtarma anahtarını kâğıda yaz</h1>
      <p className="lead">
        Ana parolanı unutursan kasayı yalnızca bu anahtar açar.
      </p>
      <div className="printable">
        <p className="print-only">
          VaultKey kurtarma anahtarı · {new Date().toLocaleDateString("tr-TR")}
        </p>
        <div className="key" aria-label="Kurtarma anahtarı">
          {groups.map((group, i) => (
            <span key={i}>
              {group}
              <i>{i + 1}</i>
            </span>
          ))}
        </div>
        <div className="notice">
          Kasa dosyasıyla aynı yerde saklama. Bu anahtarı ve kasa dosyasını
          birlikte bulan kişi kasayı açabilir.
        </div>
      </div>
      <p className="hint">
        Yazdırırsan yazıcı kuyruğunda veya PDF olarak kaydedersen diskte kopya
        kalabilir.
      </p>
      <div className="check">
        <input
          id={checkId}
          type="checkbox"
          checked={saved}
          onChange={(e) => {
            setSaved(e.currentTarget.checked);
          }}
        />
        <label htmlFor={checkId}>
          Anahtarı yazdım veya yazdırdım, güvenli bir yerde saklayacağım.
        </label>
      </div>
      <div className="row">
        <button
          type="button"
          className="btn ghost"
          onClick={() => {
            window.print();
          }}
        >
          <Icon name="printer" />
          Yazdır
        </button>
        <button
          type="button"
          className="btn primary auto"
          disabled={!saved}
          onClick={onContinue}
        >
          Doğrulamaya geç
        </button>
      </div>
    </>
  );
}

/** Rastgele seçilmiş 3 grubu sorar. Anahtar bu ekranda artık gösterilmez. */
export function VerifyGroups({
  groups,
  busy,
  error,
  onSubmit,
  onRestart,
}: {
  groups: [number, number, number];
  busy: boolean;
  error: string | null;
  onSubmit: (answers: string[]) => void;
  onRestart: () => void;
}) {
  const baseId = useId();
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        const form = e.currentTarget;
        const inputs = Array.from(form.querySelectorAll("input"));
        const answers = inputs.map((input) => input.value);
        onSubmit(answers);
      }}
    >
      <h1>Anahtarı doğrula</h1>
      <p className="lead">
        Kâğıttaki anahtardan istenen grupları yaz. Böylece doğru yazdığından
        emin oluruz.
      </p>
      <div className="groups">
        {groups.map((g) => (
          <div key={g}>
            <label htmlFor={`${baseId}-${String(g)}`}>{g + 1}. grup</label>
            <input
              id={`${baseId}-${String(g)}`}
              className="group-input"
              maxLength={4}
              autoComplete="off"
              autoCapitalize="characters"
              spellCheck={false}
              required
            />
          </div>
        ))}
      </div>
      <ErrorText error={error} />
      <button type="submit" className="btn primary" disabled={busy}>
        {busy ? "Kaydediliyor…" : "Doğrula ve kaydet"}
      </button>
      <div className="row">
        <button type="button" className="link" onClick={onRestart}>
          Anahtarı yanlış yazdım, baştan başla
        </button>
      </div>
    </form>
  );
}
