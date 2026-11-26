# Passy

Local-first encrypted password & 2FA manager for **Windows** and **Android** (Rust `vault-core` + Tauri v2 + Svelte 5).

## Quick Commands (run from repo root)

### 1. Install dependencies
```bash
npm install
```

### 2. Windows
```bash
npm run win:dev      # run in dev mode
npm run win:build    # build release (.exe / .msi)
```

### 3. Android (seamless updates with permanent local keystore)
```bash
npm run android:init     # once on a new machine (creates Android project)
npm run android:build    # build & sign release APK -> passy-release.apk
npm run android:install  # build, sign & update-install directly on USB-connected phone
```

- Signing key is created once at `~/.android/passy-release.jks` (outside git). Keep this file so every future `npm run android:install` updates Passy in place without losing your vault or fingerprint settings.
- **Prerequisites:** Rust (`rustup`), Node.js 20+. For Android: Android Studio SDK + NDK and `rustup target add aarch64-linux-android`.
