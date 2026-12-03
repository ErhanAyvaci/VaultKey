import { readdirSync, readFileSync } from "node:fs";
import { expect, it } from "vitest";

interface TauriConfig {
  app: {
    withGlobalTauri: boolean;
    windows: Record<string, unknown>[];
    security: { csp: Record<string, string>; capabilities: string[] };
  };
}

const readJson = (path: string): unknown =>
  JSON.parse(readFileSync(path, "utf8"));

const config = readJson("src-tauri/tauri.conf.json") as TauriConfig;

it("üretim CSP'si uzak kaynağa ve satır içi koda izin vermez", () => {
  const { csp } = config.app.security;
  expect(csp["default-src"]).toBe("'none'");
  expect(csp["script-src"]).toBe("'self'");
  expect(JSON.stringify(csp)).not.toMatch(/unsafe|https:|wss?:|\*/);
});

it("arayüze hiçbir Tauri yetkisi verilmez", () => {
  expect(config.app.withGlobalTauri).toBe(false);
  expect(readdirSync("src-tauri/capabilities")).toEqual(["main.json"]);
  expect(readJson("src-tauri/capabilities/main.json")).toMatchObject({
    permissions: [],
  });
  expect(config.app.security.capabilities).toEqual(["main"]);
});

it("pencere gizli modda, otomatik doldurma ve geliştirici araçları kapalı", () => {
  expect(config.app.windows).toHaveLength(1);
  expect(config.app.windows[0]).toMatchObject({
    incognito: true,
    generalAutofillEnabled: false,
    devtools: false,
    browserExtensionsEnabled: false,
  });
});
