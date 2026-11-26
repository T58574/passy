<script lang="ts">
  import { onMount, onDestroy, tick } from "svelte";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import {
    biometricCipher,
    checkStatus as checkBiometricStatus,
  } from "@tauri-apps/plugin-biometric";
  import {
    Format,
    checkPermissions as checkCameraPermissions,
    requestPermissions as requestCameraPermissions,
    scan as scanBarcode,
  } from "@tauri-apps/plugin-barcode-scanner";
  import {
    api,
    formatDate,
    formatTotpCode,
    gradientCss,
    type Account,
    type MergeReport,
    type SecurityAuditReport,
    type ServiceSummary,
    type ServiceView,
    type SyncSessionInfo,
    type TotpCode,
    type TotpConfig,
    type VaultStatus,
  } from "./lib/api";
  import {
    dict,
    loadInitialLang,
    saveLang,
    type DictKey,
    type Lang,
  } from "./lib/i18n";

  type Tab = "search" | "service" | "totp" | "add" | "audit" | "settings";
  type NavState = {
    tab: Tab;
    serviceName: string | null;
    expandedId: string | null;
  };

  const AUTOLOCK_STORAGE_KEY = "passy_autolock_minutes";
  const NAV_STORAGE_KEY = "passy_nav_state";
  const AUTOLOCK_OPTIONS = [
    { label: "1 min", value: 1 },
    { label: "5 min", value: 5 },
    { label: "15 min", value: 15 },
    { label: "30 min", value: 30 },
    { label: "Never", value: 0 },
  ];

  let status = $state<VaultStatus | null>(null);
  let tab = $state<Tab>("search");
  let masterPassword = $state("");
  let confirmPassword = $state("");
  let authError = $state("");
  let loading = $state(false);

  // Search & services
  let searchQuery = $state("");
  let searchInputEl = $state<HTMLInputElement | null>(null);
  let services = $state<ServiceSummary[]>([]);
  let searchResults = $state<Account[]>([]);

  // Active service view & cell management
  let currentService = $state<ServiceView | null>(null);
  let expandedId = $state<string | null>(null);
  let totpMap = $state<Record<string, TotpCode>>({});
  let copiedKey = $state<string | null>(null);
  let toastMessage = $state<string | null>(null);

  // Dedicated 2FA tab state
  let totpAccounts = $state<Account[]>([]);
  let totpSearch = $state("");
  let showAddTotpPanel = $state(false);
  let newTotpService = $state("");
  let newTotpUsername = $state("");
  let newTotpInput = $state("");
  let totpFormError = $state("");
  let scanningQr = $state(false);

  // Service rename / delete sheet
  let sheetService = $state<string | null>(null);
  let renameValue = $state("");
  let confirmDeleteService = $state(false);
  let sheetBusy = $state(false);

  // Add / Edit form
  let editingAccountId = $state<string | null>(null);
  let formService = $state("");
  let formUsername = $state("");
  let formPassword = $state("");
  let formShowPassword = $state(false);
  let formTotpInput = $state("");
  let formNotes = $state("");
  let formError = $state("");

  // Audit / Breach check (Book tab)
  let auditReport = $state<SecurityAuditReport | null>(null);
  let breachChecking = $state(false);
  let auditError = $state("");

  // Settings / Sync / Transfer / Reset
  let syncSession = $state<SyncSessionInfo | null>(null);
  let syncMode = $state<"send" | "receive" | null>(null);
  let syncUriInput = $state("");
  let syncStatus = $state("");
  let transferPassword = $state("");
  let transferPayload = $state("");
  let transferStatus = $state("");
  let autoLockMinutes = $state<number>(5);
  let confirmResetStep = $state<"none" | "clear" | "factory">("none");
  let lang = $state<Lang>(loadInitialLang());

  function t(key: DictKey): string {
    return dict[lang][key];
  }

  function setLang(next: Lang) {
    lang = next;
    saveLang(next);
  }

  let totpTimer: ReturnType<typeof setInterval> | null = null;
  let toastTimer: ReturnType<typeof setTimeout> | null = null;
  let longPressTimer: ReturnType<typeof setTimeout> | null = null;
  let longPressTriggered = false;
  let hiddenAt: number | null = null;
  let suppressHistoryPush = false;

  // Edge-swipe back state
  let swipeStartX = 0;
  let swipeStartY = 0;
  let swipeTracking = false;

  const isAndroid =
    typeof navigator !== "undefined" && /Android/i.test(navigator.userAgent);
  let biometricAvailable = $state(false);
  let biometricBusy = $state(false);
  let biometricPromptDismissed = $state(false);
  let autoBiometricTried = $state(false);

  function showToast(msg: string) {
    toastMessage = msg;
    if (toastTimer) clearTimeout(toastTimer);
    toastTimer = setTimeout(() => {
      toastMessage = null;
    }, 2000);
  }

  function loadAutoLockSetting(): number {
    try {
      const raw = localStorage.getItem(AUTOLOCK_STORAGE_KEY);
      if (raw !== null) {
        const parsed = Number(raw);
        if (!Number.isNaN(parsed) && parsed >= 0) return parsed;
      }
    } catch {
      // ignore storage errors
    }
    return 5;
  }

  function setAutoLockSetting(minutes: number) {
    autoLockMinutes = minutes;
    try {
      localStorage.setItem(AUTOLOCK_STORAGE_KEY, String(minutes));
    } catch {
      // ignore
    }
    showToast(
      minutes === 0 ? "Auto-lock disabled" : `Auto-lock set to ${minutes} min`
    );
  }

  function persistNavState() {
    try {
      const nav: NavState = {
        tab,
        serviceName: currentService?.service ?? null,
        expandedId,
      };
      sessionStorage.setItem(NAV_STORAGE_KEY, JSON.stringify(nav));
    } catch {
      // ignore
    }
  }

  function pushNavHistory() {
    persistNavState();
    if (suppressHistoryPush) return;
    const nav: NavState = {
      tab,
      serviceName: currentService?.service ?? null,
      expandedId,
    };
    try {
      window.history.pushState(nav, "");
    } catch {
      // ignore
    }
  }

  async function restoreNavState() {
    try {
      const raw = sessionStorage.getItem(NAV_STORAGE_KEY);
      if (!raw) return;
      const saved = JSON.parse(raw) as NavState;
      suppressHistoryPush = true;
      if (saved.tab === "service" && saved.serviceName) {
        const view = await api.getServiceAccounts(saved.serviceName);
        if (view.accounts.length > 0) {
          currentService = view;
          expandedId = saved.expandedId;
          tab = "service";
          await refreshTotpCodes();
          return;
        }
      } else if (saved.tab === "totp") {
        await openTotpTab(false);
        return;
      } else if (saved.tab === "audit") {
        await openAuditTab(false);
        return;
      } else if (saved.tab === "settings") {
        tab = "settings";
        return;
      }
      tab = "search";
    } catch {
      tab = "search";
    } finally {
      suppressHistoryPush = false;
    }
  }

  async function navigateBack(): Promise<boolean> {
    if (sheetService) {
      closeServiceSheet();
      return true;
    }
    if (tab === "service" && expandedId) {
      expandedId = null;
      persistNavState();
      return true;
    }
    if (tab !== "search") {
      suppressHistoryPush = true;
      await openSearchTab(false);
      suppressHistoryPush = false;
      return true;
    }
    return false;
  }

  async function handlePopState(e: PopStateEvent) {
    if (!status?.unlocked) return;
    if (sheetService) {
      closeServiceSheet();
      window.history.pushState({ tab, serviceName: currentService?.service ?? null, expandedId }, "");
      return;
    }

    const state = e.state as NavState | null;
    suppressHistoryPush = true;
    try {
      if (state && state.tab) {
        if (state.tab === "service" && state.serviceName) {
          currentService = await api.getServiceAccounts(state.serviceName);
          expandedId = state.expandedId ?? null;
          tab = "service";
          await refreshTotpCodes();
        } else if (state.tab === "totp") {
          await openTotpTab(false);
        } else if (state.tab === "audit") {
          await openAuditTab(false);
        } else if (state.tab === "settings") {
          tab = "settings";
        } else {
          expandedId = null;
          tab = "search";
          await loadServices();
        }
      } else {
        await navigateBack();
      }
      persistNavState();
    } finally {
      suppressHistoryPush = false;
    }
  }

  function handleTouchStart(e: TouchEvent) {
    if (!status?.unlocked || e.touches.length !== 1) return;
    const t = e.touches[0];
    // Left-edge swipe gesture for back navigation
    if (t.clientX <= 34 && (tab !== "search" || expandedId !== null || sheetService !== null)) {
      swipeStartX = t.clientX;
      swipeStartY = t.clientY;
      swipeTracking = true;
    } else {
      swipeTracking = false;
    }
  }

  function handleTouchEnd(e: TouchEvent) {
    if (!swipeTracking || e.changedTouches.length !== 1) return;
    swipeTracking = false;
    const t = e.changedTouches[0];
    const dx = t.clientX - swipeStartX;
    const dy = Math.abs(t.clientY - swipeStartY);
    if (dx > 64 && dy < 56) {
      void navigateBack();
    }
  }

  async function handleVisibilityChange() {
    if (!status?.unlocked) return;
    if (document.hidden) {
      hiddenAt = Date.now();
      persistNavState();
      return;
    }
    // Returned to foreground
    if (hiddenAt !== null && autoLockMinutes > 0) {
      const elapsedMs = Date.now() - hiddenAt;
      if (elapsedMs >= autoLockMinutes * 60_000) {
        hiddenAt = null;
        await handleLock();
        if (biometricAvailable && status?.biometric_enrolled) {
          autoBiometricTried = true;
          void handleBiometricUnlock();
        }
        return;
      }
    }
    hiddenAt = null;
    if (tab === "service" && currentService) {
      void refreshTotpCodes();
    }
  }

  async function initBiometrics() {
    try {
      const bio = await checkBiometricStatus();
      biometricAvailable = Boolean(bio.isAvailable);
    } catch {
      biometricAvailable = false;
    }
  }

  async function handleBiometricUnlock() {
    if (biometricBusy || !biometricAvailable || !status?.biometric_enrolled) return;
    biometricBusy = true;
    authError = "";
    try {
      const blob = await api.getBiometricBlob();
      const { data } = await biometricCipher("Unlock Passy", {
        title: "Unlock Passy",
        subtitle: "Use your fingerprint instead of master password",
        cancelTitle: "Use password",
        dataToDecrypt: blob,
      });
      status = await api.unlockVault(data);
      masterPassword = "";
      confirmPassword = "";
      await loadServices();
      await restoreNavState();
      window.history.replaceState(
        { tab, serviceName: currentService?.service ?? null, expandedId },
        ""
      );
    } catch (err) {
      const msg = String(err);
      if (!/cancel/i.test(msg)) {
        authError = `Fingerprint unlock failed: ${msg}`;
      }
    } finally {
      biometricBusy = false;
    }
  }

  async function handleEnableBiometric() {
    if (biometricBusy || !biometricAvailable) return;
    biometricBusy = true;
    try {
      const secret = await api.getBiometricSecretForEnroll();
      const { data } = await biometricCipher("Enable fingerprint unlock", {
        title: "Enable Fingerprint",
        subtitle: "Confirm your fingerprint to unlock Passy",
        cancelTitle: "Cancel",
        dataToEncrypt: secret,
      });
      await api.saveBiometricBlob(data);
      status = await api.getStatus();
      biometricPromptDismissed = true;
      showToast("Fingerprint unlock enabled");
    } catch (err) {
      const msg = String(err);
      if (!/cancel/i.test(msg)) {
        showToast(`Fingerprint setup failed: ${msg}`);
      }
    } finally {
      biometricBusy = false;
    }
  }

  async function handleDisableBiometric() {
    if (biometricBusy) return;
    biometricBusy = true;
    try {
      await api.clearBiometricBlob();
      status = await api.getStatus();
      showToast("Fingerprint unlock disabled");
    } catch (err) {
      showToast(`Failed: ${err}`);
    } finally {
      biometricBusy = false;
    }
  }

  async function refreshStatus() {
    autoLockMinutes = loadAutoLockSetting();
    await initBiometrics();
    status = await api.getStatus();
    if (status.unlocked) {
      await loadServices();
      await restoreNavState();
      window.history.replaceState(
        { tab, serviceName: currentService?.service ?? null, expandedId },
        ""
      );
    } else if (
      status.exists &&
      biometricAvailable &&
      status.biometric_enrolled &&
      !autoBiometricTried
    ) {
      autoBiometricTried = true;
      void handleBiometricUnlock();
    }
  }

  async function loadServices() {
    services = await api.listServices();
  }

  async function handleAuthSubmit(e: Event) {
    e.preventDefault();
    authError = "";
    loading = true;
    try {
      if (!status?.exists) {
        if (masterPassword.length < 4) {
          authError = "Minimum 4 characters";
          return;
        }
        if (masterPassword !== confirmPassword) {
          authError = "Passwords do not match";
          return;
        }
        status = await api.createVault(masterPassword);
      } else {
        status = await api.unlockVault(masterPassword);
      }
      masterPassword = "";
      confirmPassword = "";
      await loadServices();
      tab = "search";
      window.history.replaceState({ tab: "search", serviceName: null, expandedId: null }, "");
      persistNavState();
      if (!isAndroid) {
        await focusSearch();
      }
    } catch (err) {
      authError = String(err);
    } finally {
      loading = false;
    }
  }

  async function handleLock() {
    await api.lockVault();
    services = [];
    currentService = null;
    expandedId = null;
    syncSession = null;
    auditReport = null;
    sheetService = null;
    confirmResetStep = "none";
    autoBiometricTried = false;
    status = await api.getStatus();
  }

  async function focusSearch() {
    await tick();
    searchInputEl?.focus();
  }

  async function openSearchTab(pushHistory = true) {
    tab = "search";
    expandedId = null;
    sheetService = null;
    await loadServices();
    if (pushHistory) pushNavHistory();
    if (!isAndroid) {
      await focusSearch();
    }
  }

  async function openService(serviceName: string, focusAccountId?: string) {
    currentService = await api.getServiceAccounts(serviceName);
    expandedId = focusAccountId ?? null;
    tab = "service";
    pushNavHistory();
    await refreshTotpCodes();
  }

  function expandAccount(id: string) {
    if (expandedId === id) {
      expandedId = null;
      persistNavState();
      return;
    }
    expandedId = id;
    pushNavHistory();
  }

  // Service cell management (rename / delete)
  function openServiceSheet(serviceName: string) {
    sheetService = serviceName;
    renameValue = serviceName;
    confirmDeleteService = false;
  }

  function closeServiceSheet() {
    sheetService = null;
    confirmDeleteService = false;
  }

  function startTileLongPress(serviceName: string) {
    longPressTriggered = false;
    if (longPressTimer) clearTimeout(longPressTimer);
    longPressTimer = setTimeout(() => {
      longPressTriggered = true;
      openServiceSheet(serviceName);
    }, 450);
  }

  function cancelTileLongPress() {
    if (longPressTimer) {
      clearTimeout(longPressTimer);
      longPressTimer = null;
    }
  }

  function handleTileClick(serviceName: string) {
    if (longPressTriggered) {
      longPressTriggered = false;
      return;
    }
    void openService(serviceName);
  }

  async function handleRenameService(e: Event) {
    e.preventDefault();
    if (!sheetService || sheetBusy) return;
    const nextName = renameValue.trim();
    if (!nextName || nextName === sheetService) {
      closeServiceSheet();
      return;
    }
    sheetBusy = true;
    try {
      await api.renameService(sheetService, nextName);
      await loadServices();
      if (tab === "service" && currentService?.service === sheetService) {
        currentService = await api.getServiceAccounts(nextName);
      }
      showToast(`Renamed to "${nextName}"`);
      closeServiceSheet();
    } catch (err) {
      showToast(`Rename failed: ${err}`);
    } finally {
      sheetBusy = false;
    }
  }

  async function handleDeleteService() {
    if (!sheetService || sheetBusy) return;
    if (!confirmDeleteService) {
      confirmDeleteService = true;
      return;
    }
    sheetBusy = true;
    try {
      const target = sheetService;
      const count = await api.deleteService(target);
      await loadServices();
      closeServiceSheet();
      if (tab === "service" && currentService?.service === target) {
        await openSearchTab(false);
      }
      showToast(`Deleted "${target}" (${count})`);
    } catch (err) {
      showToast(`Delete failed: ${err}`);
    } finally {
      sheetBusy = false;
    }
  }

  async function handleResetVault(factory: boolean) {
    const step = factory ? "factory" : "clear";
    if (confirmResetStep !== step) {
      confirmResetStep = step;
      return;
    }
    try {
      status = await api.resetVault(factory);
      confirmResetStep = "none";
      services = [];
      currentService = null;
      expandedId = null;
      searchQuery = "";
      searchResults = [];
      sessionStorage.removeItem(NAV_STORAGE_KEY);
      if (factory) {
        showToast("Vault completely reset");
      } else {
        tab = "search";
        showToast("All accounts cleared");
      }
    } catch (err) {
      showToast(`Reset failed: ${err}`);
    }
  }

  async function handleSearchInput() {
    const q = searchQuery.trim();
    if (!q) {
      searchResults = [];
      return;
    }
    searchResults = await api.searchAccounts(q);
  }

  async function handleSearchKeydown(e: KeyboardEvent) {
    if (e.key === "Enter" && searchResults.length > 0) {
      e.preventDefault();
      const first = searchResults[0];
      await openService(first.service, first.id);
    } else if (e.key === "Escape") {
      searchQuery = "";
      searchResults = [];
    }
  }

  async function copyField(key: string, value: string, label: string) {
    if (!value) return;
    try {
      await api.copySecret(value, 25);
      copiedKey = key;
      showToast(`${label} copied`);
      setTimeout(() => {
        if (copiedKey === key) copiedKey = null;
      }, 1200);
    } catch (err) {
      showToast(`Copy failed: ${err}`);
    }
  }

  async function refreshTotpCodes() {
    const list: Account[] =
      tab === "totp"
        ? totpAccounts
        : currentService
          ? currentService.accounts
          : [];
    if (list.length === 0) return;
    const next: Record<string, TotpCode> = {};
    for (const acc of list) {
      if (acc.totp) {
        try {
          next[acc.id] = await api.getTotpCode(acc.totp);
        } catch {
          // ignore malformed secret
        }
      }
    }
    totpMap = next;
  }

  async function scanQrCode(): Promise<string | null> {
    if (!isAndroid || scanningQr) return null;
    scanningQr = true;
    try {
      const perm = await checkCameraPermissions();
      if (perm !== "granted") {
        const req = await requestCameraPermissions();
        if (req !== "granted") {
          showToast("Camera permission denied");
          return null;
        }
      }
      const scanned = await scanBarcode({
        windowed: false,
        formats: [Format.QRCode],
      });
      return scanned.content?.trim() || null;
    } catch (err) {
      const msg = String(err);
      if (!/cancel/i.test(msg)) {
        showToast(`QR scan failed: ${msg}`);
      }
      return null;
    } finally {
      scanningQr = false;
    }
  }

  async function openTotpTab(pushHistory = true) {
    tab = "totp";
    showAddTotpPanel = false;
    totpFormError = "";
    if (pushHistory) pushNavHistory();
    totpAccounts = await api.listTotpAccounts();
    await refreshTotpCodes();
  }

  async function handleScanGoogleAuthQr() {
    const content = await scanQrCode();
    if (!content) return;
    try {
      const added = await api.importTotpEntries(content);
      totpAccounts = await api.listTotpAccounts();
      await refreshTotpCodes();
      showToast(
        added > 0
          ? `Imported ${added} 2FA code${added === 1 ? "" : "s"}`
          : "All codes from this QR are already in Passy"
      );
    } catch (err) {
      showToast(`Not a valid 2FA QR: ${err}`);
    }
  }

  async function handleAddTotpSubmit(e: Event) {
    e.preventDefault();
    totpFormError = "";
    const raw = newTotpInput.trim();
    if (!raw) {
      totpFormError = "Paste a Google Auth URI or Base32 secret";
      return;
    }
    try {
      if (raw.startsWith("otpauth://") || raw.startsWith("otpauth-migration://")) {
        const added = await api.importTotpEntries(raw);
        totpAccounts = await api.listTotpAccounts();
        await refreshTotpCodes();
        newTotpInput = "";
        newTotpService = "";
        newTotpUsername = "";
        showAddTotpPanel = false;
        showToast(
          added > 0
            ? `Imported ${added} 2FA code${added === 1 ? "" : "s"}`
            : "Already imported"
        );
      } else {
        const parsed = await api.parseTotpInput(raw);
        const cfg = parsed[0]?.config;
        if (!cfg) {
          totpFormError = "Invalid Base32 secret";
          return;
        }
        await api.addAccount({
          service: newTotpService.trim() || "Authenticator",
          username: newTotpUsername.trim(),
          password: "",
          totp: cfg,
          notes: "",
          totp_only: true,
        });
        totpAccounts = await api.listTotpAccounts();
        await refreshTotpCodes();
        newTotpInput = "";
        newTotpService = "";
        newTotpUsername = "";
        showAddTotpPanel = false;
        showToast("2FA code added");
      }
    } catch (err) {
      totpFormError = String(err);
    }
  }

  async function handleDeleteTotpItem(acc: Account) {
    await api.deleteAccount(acc.id);
    totpAccounts = await api.listTotpAccounts();
    await loadServices();
    showToast("2FA entry deleted");
  }

  async function handleScanSyncQr() {
    const content = await scanQrCode();
    if (!content) return;
    await handleSyncUri(content);
  }

  async function handleScanAccountTotpQr() {
    const content = await scanQrCode();
    if (!content) return;
    formTotpInput = content;
    showToast("2FA QR scanned");
  }

  const filteredTotpAccounts = $derived.by(() => {
    const q = totpSearch.trim().toLowerCase();
    if (!q) return totpAccounts;
    return totpAccounts.filter(
      (a) =>
        a.service.toLowerCase().includes(q) ||
        a.username.toLowerCase().includes(q)
    );
  });

  function openAddForm(prefillService = "") {
    editingAccountId = null;
    formService = prefillService;
    formUsername = "";
    formPassword = "";
    formShowPassword = false;
    formTotpInput = "";
    formNotes = "";
    formError = "";
    tab = "add";
    pushNavHistory();
  }

  function openEditForm(acc: Account) {
    editingAccountId = acc.id;
    formService = acc.service;
    formUsername = acc.username;
    formPassword = acc.password;
    formShowPassword = false;
    formTotpInput = acc.totp?.secret ?? "";
    formNotes = acc.notes;
    formError = "";
    tab = "add";
    pushNavHistory();
  }

  async function handleGeneratePassword() {
    formPassword = await api.generatePassword(20, true);
    formShowPassword = true;
  }

  async function handleSaveAccount(e: Event) {
    e.preventDefault();
    formError = "";
    if (!formService.trim()) {
      formError = "Service name is required";
      return;
    }

    let totpConfig: TotpConfig | null = null;
    const rawTotp = formTotpInput.trim();
    if (rawTotp) {
      try {
        const parsed = await api.parseTotpInput(rawTotp);
        if (parsed.length > 1 && !editingAccountId) {
          const imported = await api.importTotpEntries(rawTotp);
          showToast(`Imported ${imported} 2FA accounts`);
          await openSearchTab();
          return;
        }
        totpConfig = parsed[0]?.config ?? null;
      } catch (err) {
        formError = `Invalid 2FA key/URI: ${err}`;
        return;
      }
    }

    try {
      const targetService = formService.trim();
      if (editingAccountId) {
        const updated = await api.updateAccount({
          id: editingAccountId,
          service: targetService,
          username: formUsername.trim(),
          password: formPassword,
          totp: totpConfig,
          notes: formNotes,
        });
        await loadServices();
        await openService(updated.service, updated.id);
        showToast("Account updated");
      } else {
        const created = await api.addAccount({
          service: targetService,
          username: formUsername.trim(),
          password: formPassword,
          totp: totpConfig,
          notes: formNotes,
        });
        await loadServices();
        await openService(created.service, created.id);
        showToast("Account saved");
      }
    } catch (err) {
      formError = String(err);
    }
  }

  async function handleDeleteAccount() {
    if (!editingAccountId) return;
    await api.deleteAccount(editingAccountId);
    await loadServices();
    showToast("Account deleted");
    await openSearchTab();
  }

  async function openAuditTab(pushHistory = true) {
    tab = "audit";
    auditError = "";
    if (pushHistory) pushNavHistory();
    auditReport = await api.runLocalAudit();
  }

  function toggleSettingsTab() {
    confirmResetStep = "none";
    if (tab === "settings") {
      void openSearchTab();
    } else {
      tab = "settings";
      pushNavHistory();
    }
  }

  async function runHibpCheck() {
    breachChecking = true;
    auditError = "";
    try {
      auditReport = await api.checkPasswordBreaches();
      showToast("Breach check complete");
    } catch (err) {
      auditError = String(err);
    } finally {
      breachChecking = false;
    }
  }

  async function startSyncSend() {
    syncStatus = "";
    try {
      syncSession = await api.startWifiSync(120);
      syncMode = "send";
      syncStatus = t("syncHintPcSend");
    } catch (err) {
      syncStatus = `Sync error: ${err}`;
    }
  }

  async function startSyncReceiveServer() {
    syncStatus = "";
    try {
      syncSession = await api.startWifiReceive(120);
      syncMode = "receive";
      syncStatus = t("syncHintPcReceive");
    } catch (err) {
      syncStatus = `Sync error: ${err}`;
    }
  }

  async function stopSyncSend() {
    await api.stopWifiSync();
    syncSession = null;
    syncMode = null;
    syncStatus = "";
  }

  async function handleSyncUri(uri: string) {
    const trimmed = uri.trim();
    if (!trimmed) return;
    syncStatus = "Syncing...";
    try {
      if (trimmed.startsWith("passy-push://")) {
        await api.pushWifiSync(trimmed);
        syncUriInput = "";
        syncStatus = t("syncSentToPc");
        showToast(syncStatus);
      } else {
        const report = await api.receiveWifiSync(trimmed);
        syncUriInput = "";
        await loadServices();
        totpAccounts = await api.listTotpAccounts();
        syncStatus = `Synced: +${report.added} added, ${report.updated} updated`;
        showToast(syncStatus);
      }
    } catch (err) {
      syncStatus = `Sync failed: ${err}`;
    }
  }

  async function handleSyncReceive() {
    if (!syncUriInput.trim()) return;
    await handleSyncUri(syncUriInput);
  }

  async function handleExportEncrypted() {
    if (!transferPassword) {
      transferStatus = "Enter a password for encrypted export";
      return;
    }
    try {
      transferPayload = await api.exportEncrypted(transferPassword);
      await api.copySecret(transferPayload, 60);
      transferStatus = "Encrypted backup copied to clipboard";
    } catch (err) {
      transferStatus = String(err);
    }
  }

  async function handleImportEncrypted() {
    if (!transferPayload.trim() || !transferPassword) {
      transferStatus = "Provide encrypted payload and password";
      return;
    }
    try {
      const r = await api.importEncrypted(transferPayload.trim(), transferPassword);
      await loadServices();
      transferStatus = `Imported: +${r.added} added, ${r.updated} updated`;
      showToast(transferStatus);
    } catch (err) {
      transferStatus = String(err);
    }
  }

  async function handleExportJson() {
    try {
      transferPayload = await api.exportJson();
      await api.copySecret(transferPayload, 60);
      transferStatus = "Plain JSON copied (keep safe!)";
    } catch (err) {
      transferStatus = String(err);
    }
  }

  async function handleImportJson() {
    if (!transferPayload.trim()) {
      transferStatus = "Paste Passy or Bitwarden JSON first";
      return;
    }
    try {
      const r = await api.importJson(transferPayload.trim());
      await loadServices();
      transferStatus = `Imported: +${r.added} added, ${r.updated} updated`;
      showToast(transferStatus);
    } catch (err) {
      transferStatus = String(err);
    }
  }

  function handleGlobalKeydown(e: KeyboardEvent) {
    if (!status?.unlocked) return;
    if (e.key === "Escape") {
      void navigateBack();
    }
  }

  onMount(() => {
    void refreshStatus();
    const onFocus = () => {
      if (!isAndroid && status?.unlocked && tab === "search") {
        void focusSearch();
      }
    };
    window.addEventListener("focus", onFocus);
    window.addEventListener("popstate", handlePopState);
    document.addEventListener("visibilitychange", handleVisibilityChange);

    let unlistenSyncOk: UnlistenFn | null = null;
    let unlistenSyncErr: UnlistenFn | null = null;
    void listen<MergeReport>("wifi-sync-received", async (event) => {
      syncSession = null;
      syncMode = null;
      const r = event.payload;
      await loadServices();
      totpAccounts = await api.listTotpAccounts();
      syncStatus = `Synced: +${r.added} / ${r.updated}`;
      showToast(syncStatus);
    }).then((fn) => (unlistenSyncOk = fn));

    void listen<string>("wifi-sync-error", (event) => {
      syncSession = null;
      syncMode = null;
      syncStatus = `Sync failed: ${event.payload}`;
      showToast(syncStatus);
    }).then((fn) => (unlistenSyncErr = fn));

    totpTimer = setInterval(() => {
      if (tab === "totp" || (tab === "service" && currentService)) {
        void refreshTotpCodes();
      }
    }, 1000);

    return () => {
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("popstate", handlePopState);
      document.removeEventListener("visibilitychange", handleVisibilityChange);
      unlistenSyncOk?.();
      unlistenSyncErr?.();
    };
  });

  onDestroy(() => {
    if (totpTimer) clearInterval(totpTimer);
    if (toastTimer) clearTimeout(toastTimer);
    cancelTileLongPress();
  });
</script>

<svelte:window
  onkeydown={handleGlobalKeydown}
  ontouchstart={handleTouchStart}
  ontouchend={handleTouchEnd}
/>

<div class="shell" class:android={isAndroid}>
  <!-- Top Header -->
  <header class="topbar">
    <button class="brand" onclick={() => status?.unlocked && openSearchTab()}>
      Passy
    </button>
    {#if status?.unlocked}
      <button
        class="icon-btn"
        class:active={tab === "settings"}
        aria-label="Settings"
        onclick={toggleSettingsTab}
      >
        <svg viewBox="0 0 24 24" width="22" height="22" fill="currentColor">
          <path d="M19.14 12.94c.04-.31.06-.63.06-.94s-.02-.63-.06-.94l2.03-1.58a.49.49 0 0 0 .12-.61l-1.92-3.32a.49.49 0 0 0-.59-.22l-2.39.96a7.03 7.03 0 0 0-1.62-.94l-.36-2.54a.48.48 0 0 0-.48-.41h-3.84a.48.48 0 0 0-.48.41l-.36 2.54c-.59.24-1.13.57-1.62.94l-2.39-.96a.49.49 0 0 0-.59.22L2.74 8.87a.48.48 0 0 0 .12.61l2.03 1.58c-.04.31-.06.63-.06.94s.02.63.06.94l-2.03 1.58a.49.49 0 0 0-.12.61l1.92 3.32c.12.22.37.29.59.22l2.39-.96c.5.38 1.03.7 1.62.94l.36 2.54c.05.24.24.41.48.41h3.84c.24 0 .44-.17.48-.41l.36-2.54c.59-.24 1.13-.56 1.62-.94l2.39.96c.22.08.47 0 .59-.22l1.92-3.32a.49.49 0 0 0-.12-.61l-2.01-1.58ZM12 15.6A3.6 3.6 0 1 1 12 8.4a3.6 3.6 0 0 1 0 7.2Z" />
        </svg>
      </button>
    {/if}
  </header>

  <!-- Main Content -->
  <main class="stage">
    {#if !status}
      <div class="center-panel">{t("loadingVault")}</div>
    {:else if !status.unlocked}
      <div class="panel auth-panel">
        <div class="panel-header">
          <span class="panel-title">{status.exists ? t("unlock") : t("createVault")}</span>
        </div>
        <form class="auth-form" onsubmit={handleAuthSubmit}>
          <p class="auth-sub">
            {status.exists ? t("unlockSub") : t("createSub")}
          </p>
          <input
            class="field-input"
            type="password"
            placeholder={t("masterPassword")}
            autocomplete="current-password"
            bind:value={masterPassword}
          />
          {#if !status.exists}
            <input
              class="field-input"
              type="password"
              placeholder={t("confirmMasterPassword")}
              autocomplete="new-password"
              bind:value={confirmPassword}
            />
          {/if}
          {#if authError}
            <div class="error-text">{authError}</div>
          {/if}
          <button class="primary-btn" type="submit" disabled={loading}>
            {loading ? t("decrypting") : status.exists ? t("unlockVault") : t("createVault")}
          </button>
          {#if status.exists && biometricAvailable && status.biometric_enrolled}
            <button
              class="biometric-btn"
              type="button"
              onclick={handleBiometricUnlock}
              disabled={biometricBusy}
            >
              <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.9">
                <path d="M12 10a2 2 0 0 0-2 2c0 1.02-.1 2.51-.26 4" />
                <path d="M14 13.12c0 2.38 0 6.38-1 8.88" />
                <path d="M17.29 21.02c.12-.6.43-2.3.5-3.02" />
                <path d="M2 12a10 10 0 0 1 18-6" />
                <path d="M2 16h.01" />
                <path d="M21.8 16c.2-2 .131-5.354 0-6" />
                <path d="M5 19.5C5.5 18 6 15 6 12a6 6 0 0 1 .34-2" />
                <path d="M8.65 22c.21-.66.45-1.32.57-2" />
                <path d="M9 6.8a6 6 0 0 1 9 5.2v2" />
              </svg>
              <span>{biometricBusy ? t("waitingFingerprint") : t("unlockFingerprint")}</span>
            </button>
          {/if}
        </form>
      </div>
    {:else if tab === "search"}
      <!-- Search Hub -->
      <div class="panel search-panel">
        <div class="panel-header">
          <span class="panel-title">{t("search")}</span>
        </div>

        {#if biometricAvailable && !status.biometric_enrolled && !biometricPromptDismissed}
          <div class="biometric-banner">
            <div class="banner-copy">
              <strong>{t("enableFpTitle")}</strong>
              <span>{t("enableFpSub")}</span>
            </div>
            <div class="banner-actions">
              <button
                class="mini-btn accent"
                type="button"
                onclick={handleEnableBiometric}
                disabled={biometricBusy}
              >
                {t("enable")}
              </button>
              <button
                class="mini-btn"
                type="button"
                onclick={() => (biometricPromptDismissed = true)}
              >
                {t("notNow")}
              </button>
            </div>
          </div>
        {/if}

        <div class="search-box">
          <input
            bind:this={searchInputEl}
            class="search-input"
            type="search"
            enterkeyhint="search"
            autocomplete="off"
            autocorrect="off"
            autocapitalize="off"
            spellcheck="false"
            placeholder={t("searchPlaceholder")}
            bind:value={searchQuery}
            oninput={handleSearchInput}
            onkeydown={handleSearchKeydown}
          />
          <span class="search-pill" aria-hidden="true">
            <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2.2">
              <circle cx="11" cy="11" r="7" />
              <path d="m20 20-3.5-3.5" />
            </svg>
          </span>
        </div>

        {#if searchQuery.trim()}
          <div class="list-scroll">
            {#if searchResults.length === 0}
              <div class="empty-hint">{t("noMatchingAccounts")}</div>
            {:else}
              {#each searchResults as acc (acc.id)}
                <button class="account-card compact" onclick={() => openService(acc.service, acc.id)}>
                  <div class="acc-main">
                    <div class="acc-service-tag">{acc.service}</div>
                    <div class="acc-user">{acc.username || t("noUsername")}</div>
                  </div>
                  <span class="acc-date">{formatDate(acc.updated_at)}</span>
                </button>
              {/each}
            {/if}
          </div>
        {:else if services.length === 0}
          <div class="empty-state">
            <p>{t("vaultEmpty")}</p>
            <button class="primary-btn" onclick={() => openAddForm()}>{t("addFirstAccount")}</button>
          </div>
        {:else}
          <div class="service-grid">
            {#each services as svc (svc.name)}
              <button
                class="service-tile"
                onclick={() => handleTileClick(svc.name)}
                oncontextmenu={(e) => {
                  e.preventDefault();
                  openServiceSheet(svc.name);
                }}
                ontouchstart={() => startTileLongPress(svc.name)}
                ontouchend={cancelTileLongPress}
                ontouchmove={cancelTileLongPress}
                ontouchcancel={cancelTileLongPress}
              >
                <span class="tile-name">{svc.name}</span>
                {#if svc.count > 1}
                  <span class="tile-count">{svc.count}</span>
                {/if}
              </button>
            {/each}
          </div>
        {/if}
      </div>
    {:else if tab === "service" && currentService}
      <!-- Service Accounts + Clean Focus Depth -->
      <div
        class="panel service-panel"
        style:background={gradientCss(currentService.gradient)}
      >
        <div class="panel-header between">
          <button class="nav-pill-btn" aria-label="Back" onclick={() => navigateBack()}>
            <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round">
              <path d="M15 18l-6-6 6-6" />
            </svg>
          </button>

          <div class="service-header-right">
            <span class="panel-title truncate">{currentService.service}</span>
            <button
              class="nav-pill-btn small"
              aria-label="Manage service"
              onclick={() => currentService && openServiceSheet(currentService.service)}
            >
              <svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor">
                <path d="M3 17.25V21h3.75L17.81 9.94l-3.75-3.75L3 17.25Zm17.71-10.21a1 1 0 0 0 0-1.41l-2.34-2.34a1 1 0 0 0-1.41 0l-1.83 1.83 3.75 3.75 1.83-1.83Z" />
              </svg>
            </button>
          </div>
        </div>

        <div class="list-scroll focus-list">
          {#each currentService.accounts as acc (acc.id)}
            {@const isExpanded = expandedId === acc.id}
            {@const isBlurred = expandedId !== null && !isExpanded}
            {@const totp = totpMap[acc.id]}

            <div
              class="account-card"
              class:expanded={isExpanded}
              class:blurred={isBlurred}
            >
              {#if !isExpanded}
                <div
                  class="card-row"
                  role="button"
                  tabindex="0"
                  onclick={() => expandAccount(acc.id)}
                  onkeydown={(e) => e.key === "Enter" && expandAccount(acc.id)}
                >
                  <div class="acc-main">
                    <div class="acc-user">{acc.username || "(no login)"}</div>
                    <div class="acc-date">Last edit {formatDate(acc.updated_at)}</div>
                  </div>
                  <button
                    class="edit-icon"
                    aria-label="Edit account"
                    onclick={(e) => {
                      e.stopPropagation();
                      openEditForm(acc);
                    }}
                  >
                    <svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor">
                      <path d="M3 17.25V21h3.75L17.81 9.94l-3.75-3.75L3 17.25Zm17.71-10.21a1 1 0 0 0 0-1.41l-2.34-2.34a1 1 0 0 0-1.41 0l-1.83 1.83 3.75 3.75 1.83-1.83Z" />
                    </svg>
                  </button>
                </div>
              {:else}
                <!-- Tap-to-copy fields (no extra copy buttons) -->
                <div class="expanded-body">
                  <div class="field-row">
                    <button
                      class="tap-field"
                      class:copied={copiedKey === `${acc.id}:user`}
                      onclick={() => copyField(`${acc.id}:user`, acc.username, "Login")}
                    >
                      <span class="acc-user wrap">{acc.username || "(no login)"}</span>
                      <span class="acc-date">
                        {copiedKey === `${acc.id}:user`
                          ? "Copied"
                          : `Last edit ${formatDate(acc.updated_at)}`}
                      </span>
                    </button>
                    <button class="edit-icon" aria-label="Edit" onclick={() => openEditForm(acc)}>
                      <svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor">
                        <path d="M3 17.25V21h3.75L17.81 9.94l-3.75-3.75L3 17.25Zm17.71-10.21a1 1 0 0 0 0-1.41l-2.34-2.34a1 1 0 0 0-1.41 0l-1.83 1.83 3.75 3.75 1.83-1.83Z" />
                      </svg>
                    </button>
                  </div>

                  {#if acc.password}
                    <div class="field-row">
                      <button
                        class="tap-field"
                        class:copied={copiedKey === `${acc.id}:pw`}
                        onclick={() => copyField(`${acc.id}:pw`, acc.password, "Password")}
                      >
                        <span class="field-label">
                          {copiedKey === `${acc.id}:pw` ? "Password · Copied" : "Password"}
                        </span>
                        <span class="pw-dots">{"•".repeat(Math.min(acc.password.length, 20))}</span>
                      </button>
                      <button class="edit-icon" aria-label="Edit password" onclick={() => openEditForm(acc)}>
                        <svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor">
                          <path d="M3 17.25V21h3.75L17.81 9.94l-3.75-3.75L3 17.25Zm17.71-10.21a1 1 0 0 0 0-1.41l-2.34-2.34a1 1 0 0 0-1.41 0l-1.83 1.83 3.75 3.75 1.83-1.83Z" />
                        </svg>
                      </button>
                    </div>
                  {/if}

                  {#if acc.totp && totp}
                    <button
                      class="tap-field totp-block"
                      class:copied={copiedKey === `${acc.id}:totp`}
                      onclick={() => copyField(`${acc.id}:totp`, totp.code, "2FA code")}
                    >
                      <div class="totp-head">
                        <span class="field-label">
                          {copiedKey === `${acc.id}:totp` ? "2FA · Copied" : "2FA"}
                        </span>
                        <span class="totp-sec">{totp.remaining_seconds}s</span>
                      </div>
                      <span class="totp-code">{formatTotpCode(totp.code)}</span>
                      <div class="totp-bar-track">
                        <div
                          class="totp-bar-fill"
                          class:expiring={totp.remaining_seconds <= 5}
                          style:width={`${(totp.remaining_seconds / totp.period) * 100}%`}
                        ></div>
                      </div>
                    </button>
                  {/if}

                  {#if acc.notes}
                    <button
                      class="tap-field"
                      class:copied={copiedKey === `${acc.id}:notes`}
                      onclick={() => copyField(`${acc.id}:notes`, acc.notes, "Notes")}
                    >
                      <span class="field-label">
                        {copiedKey === `${acc.id}:notes` ? "Notes · Copied" : "Notes"}
                      </span>
                      <span class="notes-text">{acc.notes}</span>
                    </button>
                  {/if}

                  <button class="collapse-btn" onclick={() => (expandedId = null)}>
                    Collapse
                  </button>
                </div>
              {/if}
            </div>
          {/each}
        </div>
      </div>
    {:else if tab === "totp"}
      <!-- Dedicated 2FA / Google Authenticator Page -->
      <div class="panel totp-panel">
        <div class="panel-header between">
          <span class="panel-title">{t("totpTitle")}</span>
          <div class="totp-header-actions">
            {#if isAndroid}
              <button
                class="mini-btn accent"
                type="button"
                onclick={handleScanGoogleAuthQr}
                disabled={scanningQr}
              >
                {scanningQr ? t("scanning") : t("scanQr")}
              </button>
            {/if}
            <button
              class="mini-btn"
              type="button"
              onclick={() => (showAddTotpPanel = !showAddTotpPanel)}
            >
              {showAddTotpPanel ? t("close") : t("addShort")}
            </button>
          </div>
        </div>

        {#if showAddTotpPanel}
          <form class="settings-card" onsubmit={handleAddTotpSubmit}>
            <p class="hint-text">{t("totpPasteHint")}</p>
            <input
              class="field-input"
              autocomplete="off"
              autocorrect="off"
              autocapitalize="off"
              spellcheck="false"
              placeholder={t("totpInputPlaceholder")}
              bind:value={newTotpInput}
            />
            {#if newTotpInput.trim() && !newTotpInput.trim().startsWith("otpauth")}
              <div class="btn-row">
                <input
                  class="field-input"
                  placeholder={t("servicePlaceholder")}
                  bind:value={newTotpService}
                />
                <input
                  class="field-input"
                  placeholder={t("accountPlaceholder")}
                  bind:value={newTotpUsername}
                />
              </div>
            {/if}
            {#if totpFormError}
              <div class="error-text">{totpFormError}</div>
            {/if}
            <button class="primary-btn" type="submit">{t("importAdd2fa")}</button>
          </form>
        {/if}

        {#if totpAccounts.length > 0}
          <div class="search-box">
            <input
              class="search-input"
              type="search"
              placeholder={t("filter2fa")}
              bind:value={totpSearch}
            />
          </div>
        {/if}

        <div class="list-scroll">
          {#if totpAccounts.length === 0}
            <div class="empty-state">
              <p>{t("no2faYet")}</p>
              {#if isAndroid}
                <button class="primary-btn" onclick={handleScanGoogleAuthQr}>
                  {t("scanGoogleAuthQr")}
                </button>
              {:else}
                <button class="primary-btn" onclick={() => (showAddTotpPanel = true)}>
                  {t("addOrImport2fa")}
                </button>
              {/if}
            </div>
          {:else if filteredTotpAccounts.length === 0}
            <div class="empty-hint">{t("noMatching2fa")}</div>
          {:else}
            {#each filteredTotpAccounts as acc (acc.id)}
              {@const code = totpMap[acc.id]}
              <div class="account-card totp-list-card">
                <button
                  class="tap-field totp-block"
                  class:copied={copiedKey === `tab:${acc.id}`}
                  onclick={() => code && copyField(`tab:${acc.id}`, code.code, `${acc.service} 2FA`)}
                >
                  <div class="totp-card-top">
                    <div class="acc-main">
                      <span class="totp-service-name">{acc.service}</span>
                      {#if acc.username}
                        <span class="acc-date">{acc.username}</span>
                      {/if}
                    </div>
                    {#if code}
                      <span class="totp-sec">
                        {copiedKey === `tab:${acc.id}` ? t("copied") : `${code.remaining_seconds}s`}
                      </span>
                    {/if}
                  </div>
                  {#if code}
                    <span class="totp-code">{formatTotpCode(code.code)}</span>
                    <div class="totp-bar-track">
                      <div
                        class="totp-bar-fill"
                        class:expiring={code.remaining_seconds <= 5}
                        style:width={`${(code.remaining_seconds / code.period) * 100}%`}
                      ></div>
                    </div>
                  {/if}
                </button>
                {#if acc.totp_only}
                  <button
                    class="edit-icon"
                    aria-label="Delete 2FA"
                    onclick={() => handleDeleteTotpItem(acc)}
                  >
                    <svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor">
                      <path d="M6 19a2 2 0 0 0 2 2h8a2 2 0 0 0 2-2V7H6v12ZM19 4h-3.5l-1-1h-5l-1 1H5v2h14V4Z" />
                    </svg>
                  </button>
                {/if}
              </div>
            {/each}
          {/if}
        </div>
      </div>
    {:else if tab === "add"}
      <!-- Add / Edit Account -->
      <div class="panel form-panel">
        <div class="panel-header between">
          <button class="nav-pill-btn" aria-label="Back" onclick={() => navigateBack()}>
            <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round">
              <path d="M15 18l-6-6 6-6" />
            </svg>
          </button>
          <span class="panel-title">{editingAccountId ? t("editAccount") : t("newAccount")}</span>
        </div>

        <form class="form-scroll" onsubmit={handleSaveAccount}>
          <label class="form-group">
            <span>{t("service")}</span>
            <input class="field-input" autocomplete="off" placeholder="Steam, Google, Figma..." bind:value={formService} />
          </label>

          <label class="form-group">
            <span>{t("emailLogin")}</span>
            <input class="field-input" autocomplete="off" autocapitalize="off" placeholder="example@gmail.com" bind:value={formUsername} />
          </label>

          <div class="form-group">
            <span>{t("password")}</span>
            <div class="input-with-action">
              <input
                class="field-input"
                type={formShowPassword ? "text" : "password"}
                autocomplete="off"
                autocorrect="off"
                autocapitalize="off"
                spellcheck="false"
                placeholder={t("password")}
                bind:value={formPassword}
              />
              <button
                type="button"
                class="mini-btn"
                onclick={() => (formShowPassword = !formShowPassword)}
              >
                {formShowPassword ? t("hide") : t("show")}
              </button>
              <button type="button" class="mini-btn" onclick={handleGeneratePassword}>
                {t("gen")}
              </button>
            </div>
          </div>

          <div class="form-group">
            <span>{t("totpFieldLabel")}</span>
            <div class="input-with-action">
              <input
                class="field-input"
                autocomplete="off"
                autocorrect="off"
                autocapitalize="off"
                spellcheck="false"
                placeholder={t("totpInputPlaceholder")}
                bind:value={formTotpInput}
              />
              {#if isAndroid}
                <button
                  type="button"
                  class="mini-btn"
                  onclick={handleScanAccountTotpQr}
                  disabled={scanningQr}
                >
                  QR
                </button>
              {/if}
            </div>
          </div>

          <label class="form-group">
            <span>{t("notes")}</span>
            <textarea class="field-input area" rows="3" placeholder={t("notesPlaceholder")} bind:value={formNotes}></textarea>
          </label>

          {#if formError}
            <div class="error-text">{formError}</div>
          {/if}

          <button class="primary-btn" type="submit">
            {editingAccountId ? t("saveChanges") : t("saveAccount")}
          </button>

          {#if editingAccountId}
            <button type="button" class="danger-btn" onclick={handleDeleteAccount}>
              {t("deleteAccount")}
            </button>
          {/if}
        </form>
      </div>
    {:else if tab === "audit"}
      <!-- Book Tab: Security & Password Breach Audit -->
      <div class="panel audit-panel">
        <div class="panel-header">
          <span class="panel-title">{t("securityCheck")}</span>
        </div>

        <div class="list-scroll">
          {#if auditReport}
            <div class="audit-stats">
              <div class="stat-pill">
                <span class="stat-num" class:bad={auditReport.breached_count > 0}>
                  {auditReport.breached_count}
                </span>
                <span class="stat-lbl">{t("leaked")}</span>
              </div>
              <div class="stat-pill">
                <span class="stat-num" class:warn={auditReport.weak_count > 0}>
                  {auditReport.weak_count}
                </span>
                <span class="stat-lbl">{t("weak")}</span>
              </div>
              <div class="stat-pill">
                <span class="stat-num" class:warn={auditReport.reused_count > 0}>
                  {auditReport.reused_count}
                </span>
                <span class="stat-lbl">{t("reused")}</span>
              </div>
              <div class="stat-pill">
                <span class="stat-num">{auditReport.missing_2fa_count}</span>
                <span class="stat-lbl">{t("no2fa")}</span>
              </div>
            </div>

            <button class="primary-btn" onclick={runHibpCheck} disabled={breachChecking}>
              {breachChecking ? t("checkingHibp") : t("checkLeaksOnline")}
            </button>
            <p class="hint-text">{t("hibpHint")}</p>

            {#if auditError}
              <div class="error-text">{auditError}</div>
            {/if}

            {#each auditReport.items.filter((i) => i.is_weak || i.is_reused || (i.breach_count ?? 0) > 0) as item (item.account_id)}
              <button
                class="account-card compact"
                onclick={() => openService(item.service, item.account_id)}
              >
                <div class="acc-main">
                  <div class="acc-service-tag">{item.service}</div>
                  <div class="acc-user">{item.username || t("noLogin")}</div>
                </div>
                <div class="badges">
                  {#if (item.breach_count ?? 0) > 0}
                    <span class="badge danger">{t("leakedTimes")} ×{item.breach_count}</span>
                  {/if}
                  {#if item.is_reused}
                    <span class="badge warn">{t("reused")}</span>
                  {/if}
                  {#if item.is_weak}
                    <span class="badge warn">{t("weak")}</span>
                  {/if}
                </div>
              </button>
            {/each}
          {/if}
        </div>
      </div>
    {:else if tab === "settings"}
      <!-- Settings: Language, Auto-Lock, Biometrics, Bidirectional Wi-Fi Sync, Export/Import, Danger Zone -->
      <div class="panel settings-panel">
        <div class="panel-header between">
          <button class="nav-pill-btn" aria-label="Back" onclick={() => navigateBack()}>
            <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round">
              <path d="M15 18l-6-6 6-6" />
            </svg>
          </button>
          <span class="panel-title">{t("settings")}</span>
        </div>

        <div class="list-scroll">
          <section class="settings-card">
            <h3>{t("language")}</h3>
            <div class="chip-row">
              <button
                type="button"
                class="chip-btn"
                class:selected={lang === "en"}
                onclick={() => setLang("en")}
              >
                English
              </button>
              <button
                type="button"
                class="chip-btn"
                class:selected={lang === "ru"}
                onclick={() => setLang("ru")}
              >
                Русский
              </button>
            </div>
          </section>

          <section class="settings-card">
            <h3>{t("autoLockTitle")}</h3>
            <p class="hint-text">{t("autoLockHint")}</p>
            <div class="chip-row">
              {#each AUTOLOCK_OPTIONS as opt (opt.value)}
                <button
                  type="button"
                  class="chip-btn"
                  class:selected={autoLockMinutes === opt.value}
                  onclick={() => setAutoLockSetting(opt.value)}
                >
                  {opt.value === 0 ? t("never") : `${opt.value} ${t("minShort")}`}
                </button>
              {/each}
            </div>
          </section>

          {#if biometricAvailable}
            <section class="settings-card">
              <h3>{t("fpTitle")}</h3>
              <p class="hint-text">
                {status.biometric_enrolled ? t("fpActiveHint") : t("fpInactiveHint")}
              </p>
              {#if status.biometric_enrolled}
                <button
                  class="mini-btn full"
                  type="button"
                  onclick={handleDisableBiometric}
                  disabled={biometricBusy}
                >
                  {t("disableFp")}
                </button>
              {:else}
                <button
                  class="primary-btn"
                  type="button"
                  onclick={handleEnableBiometric}
                  disabled={biometricBusy}
                >
                  {t("enableFp")}
                </button>
              {/if}
            </section>
          {/if}

          <section class="settings-card">
            <h3>{t("syncTitle")}</h3>
            <p class="hint-text">{t("syncHint")}</p>

            {#if isAndroid}
              <div class="btn-row">
                <button
                  class="primary-btn"
                  type="button"
                  onclick={handleScanSyncQr}
                  disabled={scanningQr}
                >
                  {scanningQr ? t("scanning") : t("syncFromPc")}
                </button>
                <button
                  class="mini-btn accent"
                  type="button"
                  onclick={handleScanSyncQr}
                  disabled={scanningQr}
                >
                  {scanningQr ? t("scanning") : t("sendToPc")}
                </button>
              </div>
            {:else}
              <div class="btn-row">
                <button
                  class="primary-btn"
                  type="button"
                  onclick={() =>
                    syncMode === "send" ? stopSyncSend() : startSyncSend()
                  }
                >
                  {syncMode === "send" ? t("stopSharing") : t("sendToPhone")}
                </button>
                <button
                  class="mini-btn accent"
                  type="button"
                  onclick={() =>
                    syncMode === "receive"
                      ? stopSyncSend()
                      : startSyncReceiveServer()
                  }
                >
                  {syncMode === "receive" ? t("stopSharing") : t("syncFromPhone")}
                </button>
              </div>
            {/if}

            {#if syncSession}
              <div class="qr-box">
                {@html syncSession.qr_svg}
              </div>
              <button
                class="mini-btn full"
                type="button"
                onclick={() => syncSession && copyField("sync-uri", syncSession.uri, "Sync link")}
              >
                {t("copySyncLink")}
              </button>
            {/if}

            <div class="input-with-action" style="margin-top: 4px;">
              <input
                class="field-input"
                placeholder={t("pasteSyncPlaceholder")}
                bind:value={syncUriInput}
              />
              <button class="mini-btn" onclick={handleSyncReceive}>{t("pull")}</button>
            </div>
            {#if syncStatus}
              <div class="hint-text">{syncStatus}</div>
            {/if}
          </section>

          <section class="settings-card">
            <h3>{t("exportImport")}</h3>
            <input
              class="field-input"
              type="password"
              placeholder={t("backupPasswordPlaceholder")}
              bind:value={transferPassword}
            />
            <textarea
              class="field-input area"
              rows="3"
              placeholder={t("pasteBackupPlaceholder")}
              bind:value={transferPayload}
            ></textarea>
            <div class="btn-row">
              <button class="mini-btn" onclick={handleExportEncrypted}>{t("exportPassy")}</button>
              <button class="mini-btn" onclick={handleImportEncrypted}>{t("importPassy")}</button>
            </div>
            <div class="btn-row">
              <button class="mini-btn" onclick={handleExportJson}>{t("exportJson")}</button>
              <button class="mini-btn" onclick={handleImportJson}>{t("importJson")}</button>
            </div>
            {#if transferStatus}
              <div class="hint-text">{transferStatus}</div>
            {/if}
          </section>

          <section class="settings-card">
            {#if !isAndroid}
              <div class="meta-row">
                <span>{t("quickHotkey")}</span>
                <strong>{status.hotkey}</strong>
              </div>
            {/if}
            <button class="mini-btn full" onclick={handleLock}>{t("lockNow")}</button>
          </section>

          <section class="settings-card danger-zone">
            <h3>{t("dangerZone")}</h3>
            <p class="hint-text">{t("dangerHint")}</p>
            <button class="danger-btn" onclick={() => handleResetVault(false)}>
              {confirmResetStep === "clear" ? t("confirmClearAll") : t("clearAllAccounts")}
            </button>
            <button class="danger-btn solid" onclick={() => handleResetVault(true)}>
              {confirmResetStep === "factory" ? t("confirmResetAll") : t("resetEverything")}
            </button>
          </section>
        </div>
      </div>
    {/if}
  </main>

  <!-- Bottom Navigation Bar (Search, 2FA, +, Audit) -->
  {#if status?.unlocked}
    <nav class="bottom-nav">
      <button
        class="nav-btn"
        class:active={tab === "search" || tab === "service"}
        aria-label="Search"
        onclick={() => openSearchTab()}
      >
        <svg viewBox="0 0 24 24" width="23" height="23" fill="none" stroke="currentColor" stroke-width="2.3">
          <circle cx="11" cy="11" r="7" />
          <path d="m20 20-3.5-3.5" />
        </svg>
      </button>

      <button
        class="nav-btn"
        class:active={tab === "totp"}
        aria-label="2FA Codes"
        onclick={() => openTotpTab()}
      >
        <svg viewBox="0 0 24 24" width="23" height="23" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round">
          <path d="M12 3l7 4v5c0 5-3.5 8.5-7 9-3.5-.5-7-4-7-9V7l7-4z" />
          <path d="M9.5 12l2 2 3.5-4" />
        </svg>
      </button>

      <button
        class="nav-btn"
        class:active={tab === "add"}
        aria-label="Add account"
        onclick={() => openAddForm(tab === "service" && currentService ? currentService.service : "")}
      >
        <svg viewBox="0 0 24 24" width="25" height="25" fill="currentColor">
          <path d="M12 2a10 10 0 1 0 10 10A10 10 0 0 0 12 2Zm5 11h-4v4h-2v-4H7v-2h4V7h2v4h4Z" />
        </svg>
      </button>

      <button
        class="nav-btn"
        class:active={tab === "audit"}
        aria-label="Security audit"
        onclick={() => openAuditTab()}
      >
        <svg viewBox="0 0 24 24" width="23" height="23" fill="currentColor">
          <path d="M21 5c-1.11-.35-2.33-.5-3.5-.5-1.95 0-4.05.4-5.5 1.5-1.45-1.1-3.55-1.5-5.5-1.5S2.45 4.9 1 6v14.65c0 .25.25.5.5.5.1 0 .15-.05.25-.05C3.1 20.45 5.05 20 6.5 20c1.95 0 4.05.4 5.5 1.5 1.35-.85 3.8-1.5 5.5-1.5 1.65 0 3.35.3 4.75 1.05.1.05.15.05.25.05.25 0 .5-.25.5-.5V6c-.6-.45-1.25-.75-2-1Zm0 13.5c-1.1-.35-2.3-.5-3.5-.5-1.7 0-4.15.65-5.5 1.5V8c1.35-.85 3.8-1.5 5.5-1.5 1.2 0 2.4.15 3.5.5v11.5Z" />
        </svg>
      </button>
    </nav>
  {/if}

  <!-- Bottom Sheet: Rename or Delete Service Cell -->
  {#if sheetService}
    <div
      class="sheet-backdrop"
      role="button"
      tabindex="0"
      onclick={closeServiceSheet}
      onkeydown={(e) => e.key === "Escape" && closeServiceSheet()}
    >
      <div
        class="sheet-card"
        role="dialog"
        aria-modal="true"
        tabindex="-1"
        onclick={(e) => e.stopPropagation()}
        onkeydown={(e) => e.stopPropagation()}
      >
        <div class="sheet-handle"></div>
        <h3 class="sheet-title">{t("editServiceTitle")} "{sheetService}"</h3>
        <form class="sheet-form" onsubmit={handleRenameService}>
          <input
            class="field-input"
            placeholder={t("service")}
            bind:value={renameValue}
          />
          <button class="primary-btn" type="submit" disabled={sheetBusy}>
            {t("renameService")}
          </button>
        </form>
        <button
          class="danger-btn"
          type="button"
          onclick={handleDeleteService}
          disabled={sheetBusy}
        >
          {confirmDeleteService
            ? t("confirmDeleteService")
            : `${t("deleteService")} "${sheetService}"`}
        </button>
        <button class="mini-btn full" type="button" onclick={closeServiceSheet}>
          {t("cancel")}
        </button>
      </div>
    </div>
  {/if}

  {#if toastMessage}
    <div class="toast">{toastMessage}</div>
  {/if}
</div>

<style>
  .shell {
    height: 100%;
    display: flex;
    flex-direction: column;
    padding: max(env(safe-area-inset-top, 0px), 10px) 12px max(env(safe-area-inset-bottom, 0px), 10px);
    gap: 8px;
    background: var(--bg-app);
  }

  .shell.android {
    padding-top: max(env(safe-area-inset-top, 0px), 38px);
    padding-bottom: max(env(safe-area-inset-bottom, 0px), 16px);
  }

  .topbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 2px 6px;
    min-height: 40px;
  }

  .brand {
    font-size: 20px;
    font-weight: 600;
    letter-spacing: -0.02em;
    color: var(--text-primary);
    padding: 4px 2px;
  }

  .icon-btn {
    color: var(--text-primary);
    opacity: 0.85;
    width: 38px;
    height: 38px;
    display: grid;
    place-items: center;
    border-radius: 12px;
    transition: opacity 0.15s, background 0.15s;
  }
  .icon-btn:hover,
  .icon-btn.active {
    opacity: 1;
    background: rgba(255, 255, 255, 0.09);
  }

  .stage {
    flex: 1;
    min-height: 0;
    display: flex;
  }

  .center-panel {
    margin: auto;
    color: var(--text-secondary);
  }

  .panel {
    flex: 1;
    min-height: 0;
    min-width: 0;
    border-radius: var(--radius-panel);
    padding: 16px 14px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    overflow: hidden;
    border: 1px solid rgba(255, 255, 255, 0.06);
    background:
      radial-gradient(120% 80% at 12% 0%, rgba(96, 108, 178, 0.28) 0%, transparent 60%),
      radial-gradient(100% 80% at 92% 100%, rgba(56, 108, 128, 0.24) 0%, transparent 60%),
      linear-gradient(165deg, #1b1d28 0%, #101117 100%);
  }

  .search-panel {
    background:
      radial-gradient(115% 75% at 8% 0%, rgba(186, 86, 108, 0.42) 0%, transparent 58%),
      radial-gradient(120% 85% at 94% 96%, rgba(52, 138, 132, 0.44) 0%, transparent 62%),
      linear-gradient(168deg, #211a26 0%, #141922 52%, #11181c 100%);
  }

  .auth-panel {
    background:
      radial-gradient(125% 80% at 15% 0%, rgba(92, 104, 204, 0.44) 0%, transparent 60%),
      radial-gradient(110% 80% at 90% 100%, rgba(124, 72, 152, 0.32) 0%, transparent 60%),
      linear-gradient(165deg, #1c1e30 0%, #11121a 100%);
  }

  .audit-panel {
    background:
      radial-gradient(120% 80% at 14% 0%, rgba(52, 128, 148, 0.42) 0%, transparent 60%),
      radial-gradient(110% 80% at 92% 100%, rgba(62, 84, 148, 0.34) 0%, transparent 62%),
      linear-gradient(165deg, #16222c 0%, #10131b 100%);
  }

  .totp-panel {
    background:
      radial-gradient(120% 80% at 12% 0%, rgba(68, 118, 210, 0.42) 0%, transparent 60%),
      radial-gradient(110% 80% at 90% 96%, rgba(44, 152, 118, 0.36) 0%, transparent 62%),
      linear-gradient(165deg, #171f2e 0%, #10151b 100%);
  }

  .totp-header-actions {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .totp-list-card {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .totp-card-top {
    width: 100%;
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 8px;
  }

  .totp-service-name {
    font-size: 14px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .panel-header {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
    min-height: 36px;
    padding: 0 2px;
  }
  .panel-header.between {
    justify-content: space-between;
  }

  .service-header-right {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .panel-title {
    font-size: 18px;
    font-weight: 600;
    letter-spacing: -0.01em;
    color: #ffffff;
    text-shadow: 0 2px 10px rgba(0, 0, 0, 0.35);
  }
  .panel-title.truncate {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .nav-pill-btn {
    width: 36px;
    height: 36px;
    border-radius: 999px;
    display: grid;
    place-items: center;
    flex-shrink: 0;
    color: #ffffff;
    background: rgba(10, 11, 16, 0.42);
    border: 1px solid rgba(255, 255, 255, 0.14);
    backdrop-filter: blur(12px);
    -webkit-backdrop-filter: blur(12px);
    transition: background 0.15s, transform 0.12s;
  }
  .nav-pill-btn.small {
    width: 32px;
    height: 32px;
  }
  .nav-pill-btn:active {
    transform: scale(0.93);
    background: rgba(10, 11, 16, 0.64);
  }

  .search-box {
    display: flex;
    align-items: center;
    background: var(--bg-input);
    border: 1px solid var(--border-subtle);
    border-radius: 16px;
    padding: 6px 8px 6px 14px;
    gap: 8px;
  }

  .search-input {
    flex: 1;
    min-width: 0;
    background: transparent;
    border: none;
    outline: none;
    font-size: 15px;
    color: var(--text-primary);
  }
  .search-input::placeholder {
    color: var(--text-secondary);
  }

  .search-pill {
    display: grid;
    place-items: center;
    width: 42px;
    height: 30px;
    border-radius: 12px;
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-primary);
    flex-shrink: 0;
  }

  .service-grid {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px;
    align-content: start;
    padding-bottom: 6px;
  }

  .service-tile {
    min-width: 0;
    width: 100%;
    min-height: 84px;
    padding: 12px 10px;
    border-radius: var(--radius-card);
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 4px;
    overflow: hidden;
    transition: transform 0.12s ease, background 0.12s ease, border-color 0.12s ease;
  }
  .service-tile:hover {
    background: var(--bg-card-hover);
    border-color: var(--border-strong);
  }
  .service-tile:active {
    transform: scale(0.97);
  }

  .tile-name {
    width: 100%;
    text-align: center;
    font-size: 15px;
    font-weight: 500;
    line-height: 1.25;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
    word-break: break-word;
  }

  .tile-count {
    font-size: 11px;
    color: var(--text-muted);
  }

  .list-scroll,
  .form-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 2px 2px 10px;
    overscroll-behavior: contain;
  }

  .focus-list {
    padding: 6px 4px 16px;
  }

  .account-card {
    background: rgba(15, 16, 22, 0.88);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-card);
    padding: 14px 16px;
    transition:
      filter 0.22s ease,
      opacity 0.22s ease,
      transform 0.22s ease,
      box-shadow 0.22s ease,
      border-color 0.22s ease;
  }

  .account-card.expanded {
    background: rgba(16, 17, 23, 0.96);
    border-color: rgba(255, 255, 255, 0.18);
    box-shadow: 0 14px 32px rgba(0, 0, 0, 0.42);
    transform: scale(1.006);
  }

  .account-card.blurred {
    filter: blur(2.2px);
    opacity: 0.42;
    transform: scale(0.985);
  }

  .account-card.compact {
    display: flex;
    align-items: center;
    justify-content: space-between;
    text-align: left;
    width: 100%;
    gap: 10px;
  }

  .card-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    cursor: pointer;
    min-height: 36px;
  }

  .acc-main {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
    flex: 1;
  }

  .acc-service-tag {
    font-size: 12px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .acc-user {
    font-size: 15px;
    font-weight: 500;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .acc-user.wrap {
    white-space: normal;
    overflow-wrap: anywhere;
  }

  .acc-date {
    font-size: 11px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .edit-icon {
    color: var(--text-secondary);
    width: 34px;
    height: 34px;
    display: grid;
    place-items: center;
    border-radius: 10px;
    flex-shrink: 0;
  }
  .edit-icon:hover {
    color: #fff;
    background: rgba(255, 255, 255, 0.08);
  }

  .expanded-body {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .field-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .tap-field {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 3px;
    text-align: left;
    padding: 8px 10px;
    margin: -6px -8px;
    border-radius: 12px;
    transition: background 0.15s ease;
  }
  .tap-field:hover {
    background: rgba(255, 255, 255, 0.05);
  }
  .tap-field.copied {
    background: rgba(100, 204, 138, 0.18);
  }

  .field-label {
    font-size: 11px;
    color: var(--text-muted);
  }

  .pw-dots {
    font-size: 15px;
    letter-spacing: 2px;
    color: var(--text-primary);
  }

  .totp-block {
    width: 100%;
    gap: 6px;
  }

  .totp-head {
    width: 100%;
    display: flex;
    justify-content: space-between;
    align-items: center;
  }

  .totp-sec {
    font-size: 11px;
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
  }

  .totp-code {
    font-size: 22px;
    font-weight: 600;
    letter-spacing: 0.06em;
    font-variant-numeric: tabular-nums;
  }

  .totp-bar-track {
    width: 100%;
    height: 3px;
    border-radius: 99px;
    background: rgba(255, 255, 255, 0.12);
    overflow: hidden;
  }

  .totp-bar-fill {
    height: 100%;
    background: var(--ok);
    transition: width 0.9s linear;
  }
  .totp-bar-fill.expiring {
    background: var(--danger);
  }

  .notes-text {
    font-size: 13px;
    color: var(--text-secondary);
    line-height: 1.4;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .collapse-btn {
    align-self: flex-end;
    font-size: 12px;
    color: var(--text-muted);
    padding: 6px 10px;
    border-radius: 8px;
  }
  .collapse-btn:hover {
    color: var(--text-primary);
    background: rgba(255, 255, 255, 0.06);
  }

  .auth-form,
  .form-group {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .auth-form {
    margin: auto 0;
    gap: 12px;
  }

  .auth-sub,
  .hint-text {
    font-size: 12px;
    color: var(--text-secondary);
    line-height: 1.45;
  }

  .form-group span {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .field-input {
    width: 100%;
    min-width: 0;
    background: var(--bg-card-solid);
    border: 1px solid var(--border-subtle);
    border-radius: 12px;
    padding: 12px 13px;
    font-size: 14px;
    outline: none;
  }
  .field-input:focus {
    border-color: rgba(255, 255, 255, 0.28);
  }
  .field-input.area {
    resize: vertical;
  }

  .input-with-action {
    display: flex;
    gap: 6px;
  }

  .primary-btn {
    width: 100%;
    min-height: 44px;
    padding: 12px;
    border-radius: 14px;
    background: #ffffff;
    color: #0b0b0d;
    font-weight: 600;
    font-size: 14px;
    transition: opacity 0.15s, transform 0.1s;
  }
  .primary-btn:active {
    transform: scale(0.985);
  }
  .primary-btn:disabled {
    opacity: 0.6;
  }

  .danger-btn {
    width: 100%;
    min-height: 44px;
    padding: 11px;
    border-radius: 14px;
    background: rgba(242, 109, 109, 0.16);
    border: 1px solid rgba(242, 109, 109, 0.25);
    color: var(--danger);
    font-weight: 500;
    font-size: 14px;
  }
  .danger-btn.solid {
    background: rgba(242, 109, 109, 0.26);
    color: #ff9c9c;
  }

  .mini-btn {
    min-height: 40px;
    padding: 8px 12px;
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.1);
    color: var(--text-primary);
    font-size: 13px;
    white-space: nowrap;
  }
  .mini-btn.full {
    width: 100%;
  }
  .mini-btn.accent {
    background: #ffffff;
    color: #111114;
    font-weight: 600;
  }

  .btn-row {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }

  .chip-row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .chip-btn {
    padding: 7px 11px;
    border-radius: 10px;
    font-size: 12px;
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-secondary);
    border: 1px solid transparent;
  }
  .chip-btn.selected {
    background: #ffffff;
    color: #0b0b0d;
    font-weight: 600;
  }

  .error-text {
    color: var(--danger);
    font-size: 12px;
  }

  .empty-state,
  .empty-hint {
    margin: auto;
    text-align: center;
    color: rgba(255, 255, 255, 0.85);
    display: flex;
    flex-direction: column;
    gap: 12px;
    width: 82%;
  }

  .audit-stats {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 8px;
  }

  .stat-pill {
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: 14px;
    padding: 10px 6px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
  }

  .stat-num {
    font-size: 18px;
    font-weight: 600;
  }
  .stat-num.bad {
    color: var(--danger);
  }
  .stat-num.warn {
    color: var(--warn);
  }

  .stat-lbl {
    font-size: 11px;
    color: var(--text-muted);
  }

  .badges {
    display: flex;
    gap: 4px;
    flex-wrap: wrap;
    justify-content: flex-end;
  }

  .badge {
    font-size: 11px;
    padding: 3px 7px;
    border-radius: 8px;
  }
  .badge.danger {
    background: rgba(242, 109, 109, 0.2);
    color: var(--danger);
  }
  .badge.warn {
    background: rgba(235, 181, 94, 0.2);
    color: var(--warn);
  }

  .settings-card {
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-card);
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .settings-card.danger-zone {
    border-color: rgba(242, 109, 109, 0.22);
  }

  .settings-card h3 {
    font-size: 15px;
    font-weight: 600;
  }

  .qr-box {
    background: #ffffff;
    border-radius: 14px;
    padding: 12px;
    display: grid;
    place-items: center;
  }
  .qr-box :global(svg) {
    width: 100%;
    max-width: 220px;
    height: auto;
  }

  .meta-row {
    display: flex;
    justify-content: space-between;
    font-size: 13px;
    color: var(--text-secondary);
  }

  .bottom-nav {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    align-items: center;
    padding: 4px 8px 2px;
  }

  .nav-btn {
    display: grid;
    place-items: center;
    min-height: 44px;
    padding: 10px;
    color: var(--text-muted);
    border-radius: 14px;
    transition: color 0.15s, background 0.15s;
  }
  .nav-btn.active,
  .nav-btn:hover {
    color: #ffffff;
  }

  .sheet-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.62);
    backdrop-filter: blur(6px);
    -webkit-backdrop-filter: blur(6px);
    display: flex;
    align-items: flex-end;
    justify-content: center;
    padding: 12px;
    z-index: 50;
  }

  .sheet-card {
    width: 100%;
    max-width: 420px;
    background: #15161e;
    border: 1px solid var(--border-strong);
    border-radius: 22px;
    padding: 12px 16px max(env(safe-area-inset-bottom, 0px), 16px);
    display: flex;
    flex-direction: column;
    gap: 10px;
    box-shadow: 0 -10px 40px rgba(0, 0, 0, 0.55);
  }

  .sheet-handle {
    width: 38px;
    height: 4px;
    border-radius: 99px;
    background: rgba(255, 255, 255, 0.22);
    align-self: center;
    margin-bottom: 2px;
  }

  .sheet-title {
    font-size: 16px;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sheet-form {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .toast {
    position: fixed;
    bottom: 76px;
    left: 50%;
    transform: translateX(-50%);
    max-width: calc(100% - 32px);
    text-align: center;
    background: rgba(18, 19, 25, 0.96);
    border: 1px solid var(--border-strong);
    color: #fff;
    padding: 9px 16px;
    border-radius: 99px;
    font-size: 13px;
    pointer-events: none;
    box-shadow: 0 10px 28px rgba(0, 0, 0, 0.5);
    z-index: 60;
  }

  .biometric-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    width: 100%;
    min-height: 44px;
    padding: 12px 14px;
    border-radius: 14px;
    background: rgba(255, 255, 255, 0.1);
    border: 1px solid rgba(255, 255, 255, 0.16);
    color: #ffffff;
    font-size: 14px;
    font-weight: 500;
    transition: background 0.15s, transform 0.12s;
  }
  .biometric-btn:hover {
    background: rgba(255, 255, 255, 0.16);
  }
  .biometric-btn:active {
    transform: scale(0.98);
  }

  .biometric-banner {
    background: rgba(14, 15, 20, 0.8);
    border: 1px solid rgba(255, 255, 255, 0.12);
    border-radius: 16px;
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .banner-copy {
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 13px;
  }
  .banner-copy span {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .banner-actions {
    display: flex;
    gap: 8px;
  }
</style>
