export type Lang = "en" | "ru";

const LANG_STORAGE_KEY = "passy_lang";

export function loadInitialLang(): Lang {
  try {
    const saved = localStorage.getItem(LANG_STORAGE_KEY);
    if (saved === "ru" || saved === "en") return saved;
  } catch {
    // ignore
  }
  if (typeof navigator !== "undefined" && /^ru\b/i.test(navigator.language)) {
    return "ru";
  }
  return "en";
}

export function saveLang(lang: Lang): void {
  try {
    localStorage.setItem(LANG_STORAGE_KEY, lang);
  } catch {
    // ignore
  }
}

export const dict = {
  en: {
    loadingVault: "Loading vault...",
    unlock: "Unlock",
    createVault: "Create Vault",
    unlockSub: "Enter your master password to decrypt Passy.",
    createSub:
      "Set a master password. All accounts are encrypted locally with Argon2id + XChaCha20-Poly1305.",
    masterPassword: "Master password",
    confirmMasterPassword: "Confirm master password",
    decrypting: "Decrypting...",
    unlockVault: "Unlock Vault",
    waitingFingerprint: "Waiting for fingerprint...",
    unlockFingerprint: "Unlock with Fingerprint",
    min4Chars: "Minimum 4 characters",
    passwordsNoMatch: "Passwords do not match",

    search: "Search",
    searchPlaceholder: "Search anything",
    noMatchingAccounts: "No matching accounts",
    vaultEmpty: "Your vault is empty.",
    addFirstAccount: "Add first account",
    noUsername: "No username",
    noLogin: "(no login)",
    lastEdit: "Last edit",
    copied: "Copied",
    password: "Password",
    notes: "Notes",
    collapse: "Collapse",

    enableFpTitle: "Enable Fingerprint Unlock?",
    enableFpSub: "Use your fingerprint instead of typing the master password next time.",
    enable: "Enable",
    notNow: "Not now",

    totpTitle: "2FA Codes",
    scanQr: "Scan QR",
    scanning: "Scanning...",
    addShort: "+ Add",
    close: "Close",
    totpPasteHint:
      "Paste a Google Authenticator export URI (otpauth-migration://), standard otpauth://, or enter a Base32 key manually.",
    totpInputPlaceholder: "otpauth-migration://, otpauth:// or Base32 secret",
    servicePlaceholder: "Service (e.g. Steam)",
    accountPlaceholder: "Account / email",
    importAdd2fa: "Import / Add 2FA",
    filter2fa: "Filter 2FA codes",
    no2faYet: "No 2FA codes yet.",
    scanGoogleAuthQr: "Scan Google Auth QR",
    addOrImport2fa: "Add or Import 2FA",
    noMatching2fa: "No matching 2FA codes",

    editAccount: "Edit Account",
    newAccount: "New Account",
    service: "Service",
    emailLogin: "Email / Login",
    show: "Show",
    hide: "Hide",
    gen: "Gen",
    totpFieldLabel: "2FA Secret or Google Auth URI (optional)",
    notesPlaceholder: "Optional notes...",
    saveChanges: "Save Changes",
    saveAccount: "Save Account",
    deleteAccount: "Delete Account",
    serviceRequired: "Service name is required",

    securityCheck: "Security Check",
    leaked: "Leaked",
    weak: "Weak",
    reused: "Reused",
    no2fa: "No 2FA",
    checkingHibp: "Checking HIBP (k-Anonymity)...",
    checkLeaksOnline: "Check Password Leaks Online",
    hibpHint:
      "Uses Have I Been Pwned k-Anonymity: only the first 5 SHA-1 characters are sent. Passwords never leave your device.",
    leakedTimes: "Leaked",

    settings: "Settings",
    language: "Language",
    autoLockTitle: "Auto-Lock Grace Period",
    autoLockHint:
      "Stay unlocked when switching apps briefly. Lock automatically after being in background for:",
    never: "Never",
    minShort: "min",
    fpTitle: "Fingerprint Unlock",
    fpActiveHint:
      "Fingerprint unlock is active. Passy will prompt for your fingerprint instead of the master password.",
    fpInactiveHint:
      "Use your device fingerprint to unlock Passy quickly without typing your master password.",
    disableFp: "Disable Fingerprint Unlock",
    enableFp: "Enable Fingerprint Unlock",

    syncTitle: "Sync (PC ↔ Phone over Wi-Fi)",
    syncHint:
      "Both devices must be on the same Wi-Fi. No cloud servers, encrypted with a one-time key.",
    sendToPhone: "Send to Phone",
    syncFromPhone: "Sync from Phone",
    sendToPc: "Send to PC",
    syncFromPc: "Sync from PC",
    stopSharing: "Stop",
    copySyncLink: "Copy Sync Link",
    pasteSyncPlaceholder: "Or paste passy-sync:// / passy-push:// link",
    pull: "Go",
    syncHintPcSend: "On your phone, tap «Sync from PC» and scan this QR.",
    syncHintPcReceive: "On your phone, tap «Send to PC» and scan this QR.",
    syncSentToPc: "Vault sent to PC!",

    exportImport: "Export / Import",
    backupPasswordPlaceholder: "Backup password (for encrypted)",
    pasteBackupPlaceholder: "Paste encrypted backup, Passy JSON, or Bitwarden JSON...",
    exportPassy: "Export .passy",
    importPassy: "Import .passy",
    exportJson: "Export JSON",
    importJson: "Import JSON",
    quickHotkey: "Quick Hotkey (Windows)",
    lockNow: "Lock Vault Now",

    dangerZone: "Danger Zone",
    dangerHint:
      "Clear all saved accounts or completely wipe the vault file and start fresh.",
    clearAllAccounts: "Clear All Accounts",
    confirmClearAll: "Tap again to clear ALL accounts",
    resetEverything: "Reset Everything (Delete Vault)",
    confirmResetAll: "Tap again to DELETE entire vault",

    editServiceTitle: "Edit",
    renameService: "Rename Service",
    deleteService: "Delete",
    confirmDeleteService: "Tap again to delete & all its accounts",
    cancel: "Cancel",
  },
  ru: {
    loadingVault: "Загрузка сейфа...",
    unlock: "Вход",
    createVault: "Создать сейф",
    unlockSub: "Введи мастер-пароль для расшифровки Passy.",
    createSub:
      "Придумай мастер-пароль. Все аккаунты шифруются локально (Argon2id + XChaCha20-Poly1305).",
    masterPassword: "Мастер-пароль",
    confirmMasterPassword: "Повтори мастер-пароль",
    decrypting: "Расшифровка...",
    unlockVault: "Открыть сейф",
    waitingFingerprint: "Жду отпечаток...",
    unlockFingerprint: "Войти по отпечатку",
    min4Chars: "Минимум 4 символа",
    passwordsNoMatch: "Пароли не совпадают",

    search: "Поиск",
    searchPlaceholder: "Поиск по сайту или почте",
    noMatchingAccounts: "Ничего не найдено",
    vaultEmpty: "Сейф пока пуст.",
    addFirstAccount: "Добавить первый аккаунт",
    noUsername: "Без логина",
    noLogin: "(без логина)",
    lastEdit: "Изм.",
    copied: "Скопировано",
    password: "Пароль",
    notes: "Заметки",
    collapse: "Свернуть",

    enableFpTitle: "Включить вход по отпечатку?",
    enableFpSub: "Сможешь открывать Passy отпечатком вместо ввода мастер-пароля.",
    enable: "Включить",
    notNow: "Позже",

    totpTitle: "2FA коды",
    scanQr: "Скан QR",
    scanning: "Сканирую...",
    addShort: "+ Добавить",
    close: "Закрыть",
    totpPasteHint:
      "Вставь ссылку экспорта Google Authenticator (otpauth-migration://), обычный otpauth:// или Base32-ключ вручную.",
    totpInputPlaceholder: "otpauth-migration://, otpauth:// или Base32 ключ",
    servicePlaceholder: "Сервис (напр. Steam)",
    accountPlaceholder: "Аккаунт / почта",
    importAdd2fa: "Импортировать / Добавить 2FA",
    filter2fa: "Поиск 2FA кодов",
    no2faYet: "2FA кодов пока нет.",
    scanGoogleAuthQr: "Сканировать QR Google Auth",
    addOrImport2fa: "Добавить или импортировать 2FA",
    noMatching2fa: "Нет подходящих 2FA кодов",

    editAccount: "Редактировать",
    newAccount: "Новый аккаунт",
    service: "Сервис",
    emailLogin: "Почта / Логин",
    show: "Показ",
    hide: "Скрыть",
    gen: "Ген",
    totpFieldLabel: "2FA ключ или ссылка Google Auth (опционально)",
    notesPlaceholder: "Заметки...",
    saveChanges: "Сохранить изменения",
    saveAccount: "Сохранить аккаунт",
    deleteAccount: "Удалить аккаунт",
    serviceRequired: "Укажи название сервиса",

    securityCheck: "Проверка паролей",
    leaked: "Утекли",
    weak: "Слабые",
    reused: "Повторы",
    no2fa: "Без 2FA",
    checkingHibp: "Проверяю HIBP (k-Anonymity)...",
    checkLeaksOnline: "Проверить утечки онлайн",
    hibpHint:
      "Используется Have I Been Pwned k-Anonymity: отправляются только первые 5 символов SHA-1 хэша. Сами пароли не покидают устройство.",
    leakedTimes: "Утёк",

    settings: "Настройки",
    language: "Язык / Language",
    autoLockTitle: "Автоблокировка",
    autoLockHint:
      "Не спрашивать пароль при быстром переключении приложений. Блокировать после фона через:",
    never: "Никогда",
    minShort: "мин",
    fpTitle: "Вход по отпечатку",
    fpActiveHint:
      "Отпечаток активен. Passy будет запрашивать его вместо мастер-пароля.",
    fpInactiveHint:
      "Включи отпечаток, чтобы быстро открывать Passy без ввода мастер-пароля.",
    disableFp: "Отключить отпечаток",
    enableFp: "Включить отпечаток",

    syncTitle: "Синхронизация (ПК ↔ Телефон по Wi-Fi)",
    syncHint:
      "Оба устройства должны быть в одном Wi-Fi. Без облаков, шифрование одноразовым ключом.",
    sendToPhone: "Отправить на телефон",
    syncFromPhone: "Принять с телефона",
    sendToPc: "Отправить на ПК",
    syncFromPc: "Принять с ПК",
    stopSharing: "Остановить",
    copySyncLink: "Скопировать ссылку",
    pasteSyncPlaceholder: "Или вставь ссылку passy-sync:// / passy-push://",
    pull: "Ок",
    syncHintPcSend: "На телефоне нажми «Принять с ПК» и наведи камеру на этот QR.",
    syncHintPcReceive: "На телефоне нажми «Отправить на ПК» и наведи камеру на этот QR.",
    syncSentToPc: "База отправлена на ПК!",

    exportImport: "Экспорт / Импорт",
    backupPasswordPlaceholder: "Пароль для зашифрованного бэкапа",
    pasteBackupPlaceholder: "Вставь бэкап .passy, Passy JSON или Bitwarden JSON...",
    exportPassy: "Экспорт .passy",
    importPassy: "Импорт .passy",
    exportJson: "Экспорт JSON",
    importJson: "Импорт JSON",
    quickHotkey: "Быстрая клавиша (Windows)",
    lockNow: "Заблокировать сейф",

    dangerZone: "Опасная зона",
    dangerHint:
      "Очистить все аккаунты или полностью удалить файл сейфа и начать с нуля.",
    clearAllAccounts: "Очистить все аккаунты",
    confirmClearAll: "Нажми ещё раз, чтобы очистить ВСЕ аккаунты",
    resetEverything: "Сбросить всё (удалить сейф)",
    confirmResetAll: "Нажми ещё раз, чтобы УДАЛИТЬ весь сейф",

    editServiceTitle: "Изменить",
    renameService: "Переименовать ячейку",
    deleteService: "Удалить",
    confirmDeleteService: "Нажми ещё раз, чтобы удалить ячейку и все аккаунты",
    cancel: "Отмена",
  },
} as const;

export type DictKey = keyof typeof dict.en;
