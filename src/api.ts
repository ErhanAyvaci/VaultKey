// Rust komutlarının tipli sarmalayıcıları. Tablo: docs/PHASE3_DESIGN.md "Tauri komutları".
// Parolalar burada saklanmaz; yalnızca çağrıya geçirilir.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type StatusKind =
  | "no_vault"
  | "needs_recovery"
  | "locked"
  | "creating"
  | "unlocked"
  | "recovered";

export interface Candidate {
  kind: "tmp" | "prev";
  revision: number;
}

export interface Info {
  revision: number;
  savedAt: number;
  hasRecovery: boolean;
  newerCopy: boolean;
}

export interface Status {
  kind: StatusKind;
  candidates: Candidate[];
  info: Info | null;
  errorReportingExcluded: boolean;
}

export interface ShownKey {
  key: string;
  groups: [number, number, number];
}

export interface Notice {
  flow: "create" | "password_change" | "recovery" | null;
  newRecoveryKey: boolean;
  outcome: "saved" | "not_saved" | "unknown" | null;
}

export class VaultError extends Error {
  readonly code: string;
  constructor(code: string, message: string) {
    super(message);
    this.code = code;
  }
}

export function toVaultError(error: unknown): VaultError {
  if (error instanceof VaultError) return error;
  if (
    typeof error === "object" &&
    error !== null &&
    "code" in error &&
    "message" in error &&
    typeof error.code === "string" &&
    typeof error.message === "string"
  ) {
    return new VaultError(error.code, error.message);
  }
  return new VaultError("unknown", "Beklenmeyen bir hata oluştu.");
}

async function call<T>(command: string, args?: Record<string, unknown>) {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw toVaultError(error);
  }
}

export const api = {
  status: () => call<Status>("status"),
  createBegin: (password: string, withRecovery: boolean) =>
    call<ShownKey | null>("create_begin", { password, withRecovery }),
  createCancel: () => call<null>("create_cancel"),
  unlock: (password: string) => call<null>("unlock", { password }),
  unlockRecovery: (recoveryKey: string) =>
    call<null>("unlock_recovery", { recoveryKey }),
  recoverCandidate: (
    candidate: Candidate["kind"],
    secret: { password: string } | { recoveryKey: string },
  ) => call<null>("recover_candidate", { candidate, ...secret }),
  recoveryRekeyBegin: (newPassword: string) =>
    call<ShownKey>("recovery_rekey_begin", { newPassword }),
  changePasswordBegin: (
    currentPassword: string,
    newPassword: string,
    newRecoveryKey: boolean,
  ) =>
    call<ShownKey | null>("change_password_begin", {
      currentPassword,
      newPassword,
      newRecoveryKey,
    }),
  /** `true`: eski anahtarla açılabilen yerel kopya kalmadı. */
  verifyKey: (groups: string[]) => call<boolean>("verify_key", { groups }),
  lock: () => call<null>("lock"),
  /** Kalan saniye. */
  touch: () => call<number>("touch"),
};

export interface VaultEvents {
  onLocked: (notice: Notice) => void;
  onLateOutcome: (notice: Notice) => void;
  onWarning: (seconds: number) => void;
}

export function listenVaultEvents(handlers: VaultEvents): () => void {
  const pending: Promise<UnlistenFn>[] = [
    listen<Notice>("vault-locked", (e) => {
      handlers.onLocked(e.payload);
    }),
    listen<Notice>("vault-late-outcome", (e) => {
      handlers.onLateOutcome(e.payload);
    }),
    listen<number>("lock-warning", (e) => {
      handlers.onWarning(e.payload);
    }),
  ];
  return () => {
    for (const p of pending) {
      void p.then((unlisten) => {
        unlisten();
      });
    }
  };
}
