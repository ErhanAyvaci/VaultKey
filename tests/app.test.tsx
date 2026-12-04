// @vitest-environment jsdom
// Tüm parolalar ve anahtarlar uydurmadır.
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { Notice, Status } from "../src/api";
import { App } from "../src/App";
import { noticeText } from "../src/notices";

const invoke = vi.hoisted(() =>
  vi.fn<(cmd: string, args?: Record<string, unknown>) => Promise<unknown>>(),
);
const handlers = vi.hoisted(() => new Map<string, (e: unknown) => void>());

vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: (name: string, cb: (e: unknown) => void) => {
    handlers.set(name, cb);
    return Promise.resolve(() => {
      handlers.delete(name);
    });
  },
}));

const KEY =
  "AAAA-BBBB-CCCC-DDDD-EEEE-FFFF-GGGG-HHHH-IIII-JJJJ-KKKK-LLLL-MMMM-NNNN";

function status(kind: Status["kind"], extra: Partial<Status> = {}): Status {
  return {
    kind,
    candidates: [],
    info:
      kind === "unlocked"
        ? { revision: 1, savedAt: 0, hasRecovery: true, newerCopy: false }
        : null,
    errorReportingExcluded: true,
    ...extra,
  };
}

let current: Status;
/** Tauri komut hatası: Rust'taki `CommandError` gibi düz bir nesne. */
class Rejection {
  constructor(
    readonly code: string,
    readonly message: string,
  ) {}
}

let replies: Record<string, () => unknown>;

beforeEach(() => {
  current = status("locked");
  replies = {};
  invoke.mockReset();
  invoke.mockImplementation((cmd: string) => {
    if (cmd === "status") return Promise.resolve(current);
    if (cmd === "touch") return Promise.resolve(300);
    const result = replies[cmd]?.() ?? null;
    if (result instanceof Rejection) {
      // Tauri, komut hatalarını Error değil düz nesne olarak reddeder.
      // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors
      return Promise.reject({ code: result.code, message: result.message });
    }
    return Promise.resolve(result);
  });
});

afterEach(() => {
  cleanup();
  handlers.clear();
});

const calls = (cmd: string): unknown[] =>
  invoke.mock.calls.filter(([name]) => name === cmd).map(([, args]) => args);

function emit(name: string, payload: unknown) {
  act(() => {
    handlers.get(name)?.({ payload });
  });
}

it("kilit ekranı parolayı gönderir ve alanı hemen boşaltır", async () => {
  render(<App />);
  const field = await screen.findByLabelText<HTMLInputElement>("Ana parola");
  expect(field.type).toBe("password");
  expect(field.autocomplete).toBe("off");
  fireEvent.change(field, { target: { value: "sentetik parola 123" } });
  current = status("unlocked");
  fireEvent.click(screen.getByRole("button", { name: "Kilidi aç" }));
  expect(field.value).toBe("");
  await screen.findByText("Kasan hazır ve boş");
  expect(calls("unlock")).toEqual([{ password: "sentetik parola 123" }]);
});

it("yanlış parolada hata gösterir", async () => {
  replies.unlock = () =>
    new Rejection("wrong_key", "Parola veya anahtar yanlış.");
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Kilidi aç" }));
  expect((await screen.findByRole("alert")).textContent).toBe(
    "Parola veya anahtar yanlış.",
  );
});

it("oluşturma: anahtar gösterilir, doğrulamada artık görünmez", async () => {
  current = status("no_vault");
  replies.create_begin = () => ({ key: KEY, groups: [0, 5, 13] });
  render(<App />);
  const [pw, again] = await screen.findAllByLabelText(/Ana parola|Yeni ana/);
  if (!pw || !again) throw new Error("alan yok");
  fireEvent.change(pw, { target: { value: "uydurma uzun parola" } });
  fireEvent.change(again, { target: { value: "başka parola" } });
  fireEvent.click(screen.getByRole("button", { name: "Devam" }));
  expect((await screen.findByRole("alert")).textContent).toBe(
    "İki parola aynı değil.",
  );
  expect(calls("create_begin")).toHaveLength(0);

  fireEvent.change(pw, { target: { value: "uydurma uzun parola" } });
  fireEvent.change(again, { target: { value: "uydurma uzun parola" } });
  fireEvent.click(screen.getByRole("button", { name: "Devam" }));
  await screen.findByText("NNNN");
  expect(calls("create_begin")).toEqual([
    { password: "uydurma uzun parola", withRecovery: true },
  ]);
  const next = screen.getByRole("button", { name: "Doğrulamaya geç" });
  expect(next).toHaveProperty("disabled", true);
  fireEvent.click(screen.getByLabelText(/Anahtarı yazdım/));
  fireEvent.click(next);

  await screen.findByText("Anahtarı doğrula");
  expect(document.body.textContent).not.toContain("NNNN");
  for (const [label, value] of [
    ["1. grup", "aaaa"],
    ["6. grup", "FFFF"],
    ["14. grup", "nnnn"],
  ] as const) {
    fireEvent.change(screen.getByLabelText(label), { target: { value } });
  }
  current = status("unlocked");
  fireEvent.click(screen.getByRole("button", { name: "Doğrula ve kaydet" }));
  await screen.findByText("Kasan hazır ve boş");
  expect(calls("verify_key")).toEqual([{ groups: ["aaaa", "FFFF", "nnnn"] }]);
});

it("kilit olayında ekran ağacı sıfırlanır ve sonuç mesajı gösterilir", async () => {
  current = status("unlocked");
  render(<App />);
  fireEvent.click(
    await screen.findByRole("button", { name: "Ana parolayı değiştir" }),
  );
  expect(screen.getByText("Mevcut ana parola")).toBeTruthy();
  current = status("locked");
  emit("vault-locked", {
    flow: "password_change",
    newRecoveryKey: true,
    outcome: "unknown",
  } satisfies Notice);
  await screen.findByRole("button", { name: "Kilidi aç" });
  expect(screen.queryByText("Mevcut ana parola")).toBeNull();
  expect(document.body.textContent).toContain(
    "Değişikliğin kaydedilip kaydedilmediği bilinmiyor.",
  );
});

it("komut 'locked' dönerse arayüz sıfırlanır", async () => {
  current = status("unlocked");
  replies.change_password_begin = () => {
    current = status("locked");
    return new Rejection("locked", "Kasa kilitli.");
  };
  render(<App />);
  fireEvent.click(
    await screen.findByRole("button", { name: "Ana parolayı değiştir" }),
  );
  fireEvent.click(screen.getByRole("button", { name: "Devam" }));
  await screen.findByRole("button", { name: "Kilidi aç" });
});

it("otomatik kilit uyarısı gösterilir ve 'Açık tut' süreyi yeniler", async () => {
  current = status("unlocked");
  render(<App />);
  await screen.findByText(/sonra kilitlenir/);
  emit("lock-warning", 25);
  fireEvent.click(await screen.findByRole("button", { name: "Açık tut" }));
  await waitFor(() => {
    expect(screen.queryByText(/25 saniye/)).toBeNull();
  });
  expect(calls("touch").length).toBeGreaterThanOrEqual(2);
});

it("hata raporlama dışlanamazsa kalıcı uyarı gösterir", async () => {
  current = status("locked", { errorReportingExcluded: false });
  render(<App />);
  expect(
    (await screen.findByText(/Windows Hata Raporlama/)).textContent,
  ).toContain("çıkarılamadı");
});

it("kilit mesajları akışa göre seçilir", () => {
  const n = (
    flow: Notice["flow"],
    outcome: Notice["outcome"],
    newRecoveryKey = true,
  ): Notice => ({ flow, outcome, newRecoveryKey });
  expect(noticeText(n(null, null))).toBeNull();
  expect(noticeText(n("recovery", "not_saved"))?.body).toContain(
    "eski kurtarma anahtarı geçerli",
  );
  expect(noticeText(n("password_change", "not_saved", false))?.body).toBe(
    "Eski parola geçerli.",
  );
  expect(noticeText(n("password_change", "saved", false))?.body).toContain(
    "kurtarma kapatıldı",
  );
  expect(noticeText(n("create", "saved"))?.title).toContain("oluşturuldu");
});
