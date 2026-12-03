# VaultKey

Yerel çalışan, kişisel kullanım için parola yöneticisi. **Geliştirme aşamasındadır: kasa özelliği henüz yoktur, gerçek parola girmeyin.** Bağımsız denetimden geçmemiştir.

## Geliştirme (Windows)

Gerekenler: Node.js, Rust (MSVC), Microsoft C++ Build Tools, WebView2.

```
npm ci
npm run tauri dev
npm run tauri build
```

Kontroller: `npm run format:check`, `npm run lint`, `npm run typecheck`, `npm test`; `src-tauri` içinde `cargo fmt --check`, `cargo clippy --all-targets --locked`, `cargo audit`.

Tasarım: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), [docs/THREAT_MODEL.md](docs/THREAT_MODEL.md), [docs/ROADMAP.md](docs/ROADMAP.md)

## Lisans

[MIT](LICENSE)
