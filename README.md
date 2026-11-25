# Passy

Local-first encrypted password & 2FA manager for **Windows** and **Android**, built with Rust (`vault-core`) + Tauri v2 + Svelte 5.

## Features
- **Local encrypted vault** (`Argon2id` + `XChaCha20-Poly1305` + `zstd`, atomic writes with rotating `.bak.1`..`.bak.3` backups).
- **2FA / Google Authenticator**: RFC 6238 TOTP generator with live countdown bar, `otpauth://totp/...` parser, and batch Google Authenticator `otpauth-migration://offline?data=...` Protobuf importer.
- **Tap-to-copy UX**: click any field (login, password, 2FA code, notes) to copy immediately with 25s clipboard auto-clear.
- **Auto-generated service gradients**: each service gets a deterministic dark-theme gradient backdrop.
- **QR + Local Wi-Fi Sync**: one-shot ephemeral encrypted LAN transfer triggered by scanning a single QR code.
- **Security & Leak Check**: offline audit (weak, reused, missing 2FA) + privacy-preserving Have I Been Pwned k-Anonymity breach check.
- **Global Hotkey (Windows)**: `Alt+Space` toggles & focuses the window directly on the search bar.

## Build & Run

### Prerequisites
- Rust toolchain (`rustup`)
- Node.js 20+
- For Android builds: Android SDK + NDK + `rustup target add aarch64-linux-android`

### Desktop (Windows)
```bash
cd apps/passy-app
npm install
npm run tauri dev     # development
npm run tauri build   # release installer (.exe / .msi)
```

### Mobile (Android)
```bash
cd apps/passy-app
npm install
npx tauri android init
npx tauri android dev   # run on connected device / emulator
npx tauri android build # build release APK / AAB
```
