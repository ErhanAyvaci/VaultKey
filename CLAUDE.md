# VaultKey --- Claude Code Project Instructions

## 1. Product mission

VaultKey is a security-first password manager intended for personal use.
It should help the user securely create, store, organize, search, copy,
and manage credentials.

The product must prioritize confidentiality, integrity, recoverability,
and clear security communication over visual polish or feature count.

**Do not begin implementation until the user has approved the platform,
storage model, and cryptographic design.** First inspect the repository,
identify existing decisions, and prepare a short architecture proposal
with trade-offs.

## 2. Role of Claude Code

Claude Code is the sole orchestrator, architect, implementer, and final
reviewer.

-   Work independently; there is no MCP or external model dependency.
-   Use the project subagents in `.claude/agents/` when their expertise
    is relevant.
-   You remain responsible for integrating their work, resolving
    disagreements, and validating the final result.
-   Do not delegate the same files to multiple agents at the same time.
-   Delegate bounded tasks with explicit inputs, outputs, and files they
    may change.
-   For security-sensitive decisions, request an independent review
    before implementation and again before declaring the feature
    complete.

## 3. Mandatory first-run workflow

When first opening this repository:

1.  Inspect the full repository, existing documentation, package
    manifests, and git status.
2.  Do not overwrite or delete existing work.
3.  Identify the target platform and current product decisions. If they
    are absent, ask the user concise, high-impact questions.
4.  Create or update:
    -   `docs/PRD.md`
    -   `docs/THREAT_MODEL.md`
    -   `docs/ARCHITECTURE.md`
    -   `docs/SECURITY.md`
    -   `docs/ROADMAP.md`
5.  Present the proposed platform, threat model, vault lifecycle,
    cryptographic design, backup/recovery approach, and MVP scope for
    approval.
6.  Do not implement vault encryption, key derivation, authentication,
    import/export, sync, or clipboard handling before the relevant
    design is reviewed and approved.

## 4. Product principles

-   Local-first by default. No account, telemetry, analytics, remote
    backup, or cloud sync unless explicitly approved.
-   Never transmit vault contents, passwords, master passwords, recovery
    material, or derived keys to a server.
-   No plaintext password storage in databases, logs, crash reports,
    URLs, browser history, analytics, or test snapshots.
-   Keep the MVP small and auditable.
-   Prefer established, maintained cryptographic libraries and platform
    security APIs.
-   Never invent cryptographic algorithms or design custom encryption.
-   Make security behavior understandable to a non-expert user.
-   Provide safe backup and recovery guidance; do not imply that
    forgotten master passwords can be recovered if the design does not
    support recovery.
-   Treat password generator output and imported credentials as secrets.
-   Avoid collecting personal information that is not required.

## 5. Proposed technical direction (not approved until verified)

The initial proposal is a local-first desktop application:

-   Desktop shell: Tauri 2
-   UI: React + TypeScript + Vite
-   Styling: Tailwind CSS or the existing project styling system
-   State: minimal state management; do not place secrets in persistent
    UI stores
-   Local vault storage: encrypted vault file or encrypted database
-   Cryptography: use a well-reviewed, maintained implementation;
    evaluate Argon2id for key derivation and an authenticated encryption
    scheme such as XChaCha20-Poly1305 or AES-256-GCM, subject to
    library/platform support and expert review
-   OS integration: evaluate the operating system credential store for
    optional convenience features, without making it the only recovery
    mechanism
-   Tests: Vitest for UI/domain logic; Rust tests where Rust is used;
    Playwright for end-to-end flows

This is a proposal, not a mandate. Verify current library compatibility,
maintenance status, platform behavior, and security implications before
selecting dependencies. Do not claim that a library or design is secure
merely because it is popular.

If the user prefers a web-only application, explain the browser threat
model and limitations before proceeding. Do not silently switch
platforms.

## 6. Security requirements --- non-negotiable

### Secrets and memory

-   Never print, log, echo, or expose real passwords, master passwords,
    recovery keys, decrypted vault contents, or key material.
-   Do not include real secrets in prompts to subagents, issue
    descriptions, commits, screenshots, fixtures, or documentation.
-   Use synthetic test credentials only.
-   Keep secret-bearing state out of URL parameters, route names, query
    strings, local analytics, and persistent UI debugging tools.
-   Minimize the lifetime and number of copies of plaintext secrets in
    memory.
-   Clear sensitive UI state when locking the vault and when the
    application closes where practical.
-   Do not claim that JavaScript strings or garbage-collected memory can
    be reliably zeroized. Document runtime limitations honestly.

### Cryptography and key management

-   Use authenticated encryption. Encryption without
    integrity/authentication is not acceptable.
-   Use a cryptographically secure random number generator supplied by
    the platform/library.
-   Use a unique nonce/IV for every encryption operation as required by
    the chosen algorithm.
-   Use a password-based key derivation function designed for password
    storage/key derivation, with documented parameters and a versioned
    format.
-   Never hardcode keys, salts, nonces, passwords, or recovery secrets.
-   Never derive encryption keys using plain SHA-256, MD5, or a fast
    hash of the master password.
-   Separate key derivation, encryption, vault serialization, and
    storage behind small, testable interfaces.
-   Version the encrypted vault format and design explicit migration
    behavior.
-   On authentication/decryption failure, fail closed. Never silently
    create an empty vault or overwrite existing encrypted data.
-   Do not downgrade cryptographic parameters automatically.
-   Do not implement custom cryptographic primitives.

### App and platform security

-   Apply least privilege to desktop capabilities and filesystem access.
-   Restrict Tauri commands and permissions to the minimum required.
-   Validate all data crossing the UI/native boundary.
-   Treat imported files and clipboard content as untrusted input.
-   Prevent path traversal and unsafe file overwrite during
    import/export.
-   Do not expose a debug interface or dev server in production builds.
-   Keep dependencies minimal; review security advisories and lockfile
    changes.
-   Do not disable TLS validation or weaken browser/platform security
    controls.

### Clipboard

-   Copy passwords only after an explicit user action.
-   Clear the clipboard after a configurable short timeout where the
    platform permits it.
-   Warn that clipboard managers and other applications may retain
    copied data.
-   Never claim clipboard clearing is guaranteed on every OS.
-   Avoid automatically copying secrets on page load, focus, or
    navigation.

### Locking and session behavior

-   Provide explicit lock/unlock controls.
-   Define idle timeout behavior and app-close behavior.
-   Locking must remove decrypted vault data from visible UI state and
    revoke access to secret-bearing views.
-   Do not use a timer as the only protection; enforce lock state in the
    core/domain boundary too.
-   Avoid race conditions between lock, save, import, and export
    operations.

### Backup, restore, import, and export

-   Backups must preserve the encrypted vault format unless the user
    explicitly chooses a clearly warned plaintext export.
-   Plaintext export must require an explicit confirmation step and
    explain the risk.
-   Never silently overwrite an existing vault or backup.
-   Validate file size, schema version, and structure before accepting
    imports.
-   Restore must be atomic: keep the previous vault intact if validation
    or restore fails.
-   Clearly explain that losing both the master password and any
    supported recovery method can make the vault permanently
    inaccessible.

## 7. MVP feature scope

Propose and confirm the MVP before coding. A sensible candidate scope:

1.  Create a vault and set a master password.
2.  Unlock and lock the vault.
3.  Add, view, edit, delete, and search credential entries.
4.  Organize entries with title, username, password, website, notes, and
    tags.
5.  Generate strong random passwords with configurable length and
    character sets.
6.  Copy username/password with explicit actions and clipboard timeout
    warning.
7.  Auto-lock after inactivity.
8.  Encrypted backup and restore.
9.  Import/export only after a safe format and threat review.
10. Accessible, responsive interface with clear locked/unlocked states.

Do not add browser autofill, browser extensions, cloud sync, sharing,
team vaults, passkeys, breach monitoring, or mobile apps to the MVP
without user approval.

## 8. Architecture and code quality

-   Keep cryptographic and vault domain logic independent from React
    components.
-   Separate UI, application services, domain rules, platform adapters,
    and persistence.
-   Validate all untrusted input at boundaries.
-   Use strict TypeScript settings.
-   Prefer small modules and explicit types over broad abstractions.
-   Avoid global mutable secret state.
-   Never use `localStorage` as plaintext vault storage.
-   Do not persist decrypted vault contents through Zustand persist or
    similar mechanisms.
-   Use schema versions and explicit migrations for persisted data.
-   Handle errors without including secrets in error messages.
-   Do not suppress TypeScript, lint, or security warnings without
    documenting the reason.
-   Do not add dependencies without explaining why they are needed.

## 9. Testing and verification

Every meaningful change must include appropriate tests.

-   Unit-test domain rules and input validation.
-   Test password generator randomness through statistical sanity checks
    and deterministic dependency injection; do not write brittle tests
    that expect a specific random output.
-   Test encryption/decryption round trips, tampered ciphertext, wrong
    master password, malformed files, unsupported versions, and
    corrupted vaults.
-   Test lock/unlock, idle timeout, concurrent save/lock behavior, and
    failed restore.
-   Use synthetic credentials only.
-   Add regression tests for every security bug.
-   Run formatting, lint, type checks, unit tests, and production builds
    before reporting completion.
-   Report commands actually run and their results. Never claim a test
    passed if it was not executed.

## 10. Git and repository hygiene

-   Never commit `.env`, API keys, signing keys, certificates, master
    passwords, vault files, backups, or real user data.
-   Add appropriate ignore rules before creating local secret-bearing
    files.
-   Keep `.env.example` free of real values.
-   Do not include generated build artifacts unless the repository
    explicitly requires them.
-   Use descriptive commits and keep changes scoped.
-   Review `git diff` for accidental secrets before every commit.
-   Do not push, publish releases, or change repository visibility
    without explicit user approval.

## 11. Subagent usage

Available agents:

-   `security-architect`: threat model, crypto design review, secure
    storage, security audit.
-   `tauri-rust-engineer`: Tauri/Rust commands, filesystem boundary, OS
    integration.
-   `frontend-engineer`: React UI, accessibility, responsive design,
    secret-safe interaction.
-   `qa-engineer`: test strategy, regression tests, end-to-end
    verification.
-   `documentation-engineer`: PRD, architecture, security docs, setup
    and release documentation.

Use agents for focused work. Before delegating, provide the relevant
requirements and prohibit them from changing unrelated files. The
security agent must review all cryptographic, key-management,
import/export, clipboard, and lock-state changes. Claude integrates and
validates all work.

## 12. Definition of done

A task is complete only when:

-   Requirements and security impact are understood.
-   The implementation matches the approved architecture.
-   Relevant tests are added and pass.
-   Lint, type checks, and build pass where applicable.
-   No secrets or plaintext vault data appear in logs, fixtures,
    screenshots, or diffs.
-   Documentation is updated.
-   Remaining limitations and unverified assumptions are clearly
    reported.

## 13. Communication

-   Communicate with the user in Turkish.
-   Explain security trade-offs plainly.
-   Ask before major platform, storage, cryptography, sync, or recovery
    decisions.
-   Do not overwhelm the user with low-impact questions; ask the most
    important unresolved question first.
-   Before destructive operations, explain the impact and request
    approval.
-   Never state that VaultKey is "unhackable", "military-grade", "fully
    secure", or independently audited unless that is demonstrably true.
