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

it("arayüz yalnızca VaultKey komutlarını ve olay dinlemeyi çağırabilir", () => {
  expect(config.app.withGlobalTauri).toBe(false);
  expect(readdirSync("src-tauri/capabilities")).toEqual(["main.json"]);
  const capability = readJson("src-tauri/capabilities/main.json") as {
    permissions: string[];
  };
  const extra = capability.permissions.filter((p) => !p.startsWith("allow-"));
  expect(extra).toEqual([
    "core:event:allow-listen",
    "core:event:allow-unlisten",
  ]);
  // Uygulama komutları build.rs içinde izin listesine alınır.
  const build = readFileSync("src-tauri/build.rs", "utf8");
  expect(build).toContain("AppManifest::new().commands(COMMANDS)");
  for (const p of capability.permissions.filter((p) =>
    p.startsWith("allow-"),
  )) {
    expect(build).toContain(
      `"${p.slice("allow-".length).replaceAll("-", "_")}"`,
    );
  }
  expect(config.app.security.capabilities).toEqual(["main"]);
});

it("pencere gizli modda, otomatik doldurma ve geliştirici araçları kapalı", () => {
  expect(config.app.windows).toHaveLength(1);
  expect(config.app.windows[0]).toMatchObject({
    incognito: true,
    generalAutofillEnabled: false,
    devtools: false,
    browserExtensionsEnabled: false,
    // Pencere Rust'ta, özel WebView2 ortamıyla oluşturulur (PHASE3_DESIGN Kapı 1).
    create: false,
  });
});
