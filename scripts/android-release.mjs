import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync, spawnSync } from "node:child_process";

const args = new Set(process.argv.slice(2));
const doInstall = args.has("--install");
const skipBuild = args.has("--sign-only");

const repoRoot = path.resolve(import.meta.dirname, "..");
const appDir = path.join(repoRoot, "apps", "passy-app");
const proguardPath = path.join(
  appDir,
  "src-tauri",
  "gen",
  "android",
  "app",
  "proguard-rules.pro"
);
const PROGUARD_KEEP_RULES = `# Auto-managed by scripts/android-release.mjs
# Prevent R8 full mode from stripping CameraX, ML Kit, and Tauri plugin reflection classes.
-keepattributes *Annotation*,Signature,InnerClasses,EnclosingMethod,SourceFile,LineNumberTable
-keep class app.tauri.** { *; }
-keep class com.google.mlkit.** { *; }
-keep class com.google.android.gms.** { *; }
-keep class androidx.camera.** { *; }
-keep class com.google.zxing.** { *; }
-dontwarn com.google.mlkit.**
-dontwarn com.google.android.gms.**
-dontwarn androidx.camera.**
`;

function ensureProguardRules() {
  if (fs.existsSync(path.dirname(proguardPath))) {
    fs.writeFileSync(proguardPath, PROGUARD_KEEP_RULES, "utf8");
  }
}

const unsignedApk = path.join(
  appDir,
  "src-tauri",
  "gen",
  "android",
  "app",
  "build",
  "outputs",
  "apk",
  "universal",
  "release",
  "app-universal-release-unsigned.apk"
);
const signedApk = path.join(path.dirname(unsignedApk), "passy-release.apk");

const androidDir = path.join(os.homedir(), ".android");
const keystorePath = path.join(androidDir, "passy-release.jks");
const keystorePass = process.env.PASSY_KEYSTORE_PASS || "passy-local-release";
const keyAlias = "passy";

function run(cmd, cmdArgs, opts = {}) {
  const res = spawnSync(cmd, cmdArgs, {
    stdio: "inherit",
    shell: process.platform === "win32",
    ...opts,
  });
  if (res.status !== 0) {
    process.exit(res.status ?? 1);
  }
}

function findApkSigner() {
  const sdk =
    process.env.ANDROID_HOME ||
    process.env.ANDROID_SDK_ROOT ||
    path.join(os.homedir(), "AppData", "Local", "Android", "Sdk");
  const buildTools = path.join(sdk, "build-tools");
  if (!fs.existsSync(buildTools)) {
    throw new Error(`Android build-tools not found in ${buildTools}`);
  }
  const versions = fs.readdirSync(buildTools).sort().reverse();
  const exe = process.platform === "win32" ? "apksigner.bat" : "apksigner";
  for (const ver of versions) {
    const candidate = path.join(buildTools, ver, exe);
    if (fs.existsSync(candidate)) return candidate;
  }
  throw new Error(`apksigner not found in ${buildTools}`);
}

if (!skipBuild) {
  ensureProguardRules();
  run("npm", ["--prefix", appDir, "run", "tauri", "--", "android", "build", "--apk", "--target", "aarch64"]);
}

if (!fs.existsSync(unsignedApk)) {
  console.error(`Unsigned APK not found: ${unsignedApk}`);
  process.exit(1);
}

fs.mkdirSync(androidDir, { recursive: true });
if (!fs.existsSync(keystorePath)) {
  console.log(`Creating permanent signing key at ${keystorePath}...`);
  run("keytool", [
    "-genkeypair",
    "-v",
    "-keystore",
    keystorePath,
    "-alias",
    keyAlias,
    "-keyalg",
    "RSA",
    "-keysize",
    "2048",
    "-validity",
    "10000",
    "-storepass",
    keystorePass,
    "-keypass",
    keystorePass,
    "-dname",
    "CN=Passy,O=Passy,C=US",
  ]);
}

const apksigner = findApkSigner();
console.log(`Signing APK -> ${signedApk}`);
run(apksigner, [
  "sign",
  "--ks",
  keystorePath,
  "--ks-key-alias",
  keyAlias,
  "--ks-pass",
  `pass:${keystorePass}`,
  "--key-pass",
  `pass:${keystorePass}`,
  "--out",
  signedApk,
  unsignedApk,
]);

console.log(`Signed APK ready: ${signedApk}`);

if (doInstall) {
  console.log("Installing update on connected Android device via adb...");
  run("adb", ["install", "-r", signedApk]);
  try {
    execFileSync(
      "adb",
      ["shell", "monkey", "-p", "app.passy.vault", "-c", "android.intent.category.LAUNCHER", "1"],
      { stdio: "ignore" }
    );
  } catch {
    // ignore launch error if screen is locked
  }
  console.log("Done! Passy updated on your phone.");
}
