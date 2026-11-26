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

### 3. Android
```bash
npm run android:init   # once on a new machine (creates Android project)
npm run android:dev    # run on connected phone (USB debugging)
npm run android:build  # build release APK
```

> **Prerequisites:** Rust (`rustup`), Node.js 20+. For Android: Android Studio SDK + NDK and `rustup target add aarch64-linux-android`.
