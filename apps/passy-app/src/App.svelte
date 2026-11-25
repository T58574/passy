<script lang="ts">
  import { onMount, onDestroy, tick } from "svelte";
  import {
    biometricCipher,
    checkStatus as checkBiometricStatus,
  } from "@tauri-apps/plugin-biometric";
  import {
    api,
    formatDate,
    formatTotpCode,
    gradientCss,
    type Account,
    type SecurityAuditReport,
    type ServiceSummary,
    type ServiceView,
    type SyncSessionInfo,
    type TotpCode,
    type TotpConfig,
    type VaultStatus,
  } from "./lib/api";

  type Tab = "search" | "service" | "add" | "audit" | "settings";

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

  // Active service view
  let currentService = $state<ServiceView | null>(null);
  let expandedId = $state<string | null>(null);
  let totpMap = $state<Record<string, TotpCode>>({});
  let copiedKey = $state<string | null>(null);
  let toastMessage = $state<string | null>(null);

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

  // Settings / Sync / Transfer
  let syncSession = $state<SyncSessionInfo | null>(null);
  let syncUriInput = $state("");
  let syncStatus = $state("");
  let transferPassword = $state("");
  let transferPayload = $state("");
  let transferStatus = $state("");

  let totpTimer: ReturnType<typeof setInterval> | null = null;
  let toastTimer: ReturnType<typeof setTimeout> | null = null;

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
    }, 1800);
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
      tab = "search";
      await focusSearch();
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
    await initBiometrics();
    status = await api.getStatus();
    if (status.unlocked) {
      await loadServices();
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
      await focusSearch();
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
    autoBiometricTried = false;
    status = await api.getStatus();
  }

  async function focusSearch() {
    await tick();
    searchInputEl?.focus();
  }

  async function openSearchTab() {
    tab = "search";
    expandedId = null;
    await loadServices();
    await focusSearch();
  }

  async function openService(serviceName: string, focusAccountId?: string) {
    currentService = await api.getServiceAccounts(serviceName);
    expandedId = focusAccountId ?? null;
    tab = "service";
    await refreshTotpCodes();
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
    if (!currentService) return;
    const next: Record<string, TotpCode> = {};
    for (const acc of currentService.accounts) {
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
          // Batch Google Authenticator migration QR/URI!
          const imported = await api.importTotpEntries(rawTotp);
          showToast(`Imported ${imported} 2FA accounts`);
          await loadServices();
          tab = "search";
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
    tab = "search";
  }

  async function openAuditTab() {
    tab = "audit";
    auditError = "";
    auditReport = await api.runLocalAudit();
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
      syncStatus = `Listening on ${syncSession.ip}:${syncSession.port} (120s)`;
    } catch (err) {
      syncStatus = `Sync error: ${err}`;
    }
  }

  async function stopSyncSend() {
    await api.stopWifiSync();
    syncSession = null;
    syncStatus = "";
  }

  async function handleSyncReceive() {
    if (!syncUriInput.trim()) return;
    syncStatus = "Syncing...";
    try {
      const report = await api.receiveWifiSync(syncUriInput.trim());
      syncUriInput = "";
      await loadServices();
      syncStatus = `Synced: +${report.added} added, ${report.updated} updated`;
      showToast(syncStatus);
    } catch (err) {
      syncStatus = `Sync failed: ${err}`;
    }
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
      if (tab === "service" && expandedId) {
        expandedId = null;
      } else if (tab !== "search") {
        void openSearchTab();
      }
    }
  }

  onMount(() => {
    void refreshStatus();
    window.addEventListener("focus", () => {
      if (status?.unlocked && tab === "search") {
        void focusSearch();
      }
    });
    totpTimer = setInterval(() => {
      if (tab === "service" && currentService) {
        void refreshTotpCodes();
      }
    }, 1000);
  });

  onDestroy(() => {
    if (totpTimer) clearInterval(totpTimer);
    if (toastTimer) clearTimeout(toastTimer);
  });
</script>

<svelte:window onkeydown={handleGlobalKeydown} />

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
        onclick={() => (tab = tab === "settings" ? "search" : "settings")}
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
      <div class="center-panel">Loading vault...</div>
    {:else if !status.unlocked}
      <div class="panel auth-panel">
        <div class="panel-header">
          <span class="panel-title">{status.exists ? "Unlock" : "Create Vault"}</span>
        </div>
        <form class="auth-form" onsubmit={handleAuthSubmit}>
          <p class="auth-sub">
            {status.exists
              ? "Enter your master password to decrypt Passy."
              : "Set a master password. All accounts are encrypted locally with Argon2id + XChaCha20-Poly1305."}
          </p>
          <input
            class="field-input"
            type="password"
            placeholder="Master password"
            bind:value={masterPassword}
          />
          {#if !status.exists}
            <input
              class="field-input"
              type="password"
              placeholder="Confirm master password"
              bind:value={confirmPassword}
            />
          {/if}
          {#if authError}
            <div class="error-text">{authError}</div>
          {/if}
          <button class="primary-btn" type="submit" disabled={loading}>
            {loading ? "Decrypting..." : status.exists ? "Unlock Vault" : "Create Vault"}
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
              <span>{biometricBusy ? "Waiting for fingerprint..." : "Unlock with Fingerprint"}</span>
            </button>
          {/if}
        </form>
      </div>
    {:else if tab === "search"}
      <!-- Screen 3: Search Hub -->
      <div class="panel search-panel">
        <div class="panel-header">
          <span class="panel-title">Search</span>
        </div>

        {#if biometricAvailable && !status.biometric_enrolled && !biometricPromptDismissed}
          <div class="biometric-banner">
            <div class="banner-copy">
              <strong>Enable Fingerprint Unlock?</strong>
              <span>Use your fingerprint instead of typing the master password next time.</span>
            </div>
            <div class="banner-actions">
              <button
                class="mini-btn accent"
                type="button"
                onclick={handleEnableBiometric}
                disabled={biometricBusy}
              >
                Enable
              </button>
              <button
                class="mini-btn"
                type="button"
                onclick={() => (biometricPromptDismissed = true)}
              >
                Not now
              </button>
            </div>
          </div>
        {/if}

        <div class="search-box">
          <input
            bind:this={searchInputEl}
            class="search-input"
            type="text"
            placeholder="Search anything"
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
              <div class="empty-hint">No matching accounts</div>
            {:else}
              {#each searchResults as acc (acc.id)}
                <button class="account-card compact" onclick={() => openService(acc.service, acc.id)}>
                  <div class="acc-main">
                    <div class="acc-service-tag">{acc.service}</div>
                    <div class="acc-user">{acc.username || "No username"}</div>
                  </div>
                  <span class="acc-date">{formatDate(acc.updated_at)}</span>
                </button>
              {/each}
            {/if}
          </div>
        {:else if services.length === 0}
          <div class="empty-state">
            <p>Your vault is empty.</p>
            <button class="primary-btn" onclick={() => openAddForm()}>Add first account</button>
          </div>
        {:else}
          <div class="service-grid">
            {#each services as svc (svc.name)}
              <button class="service-tile" onclick={() => openService(svc.name)}>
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
      <!-- Screen 1 & 2: Service Accounts + Blur-on-Expand Focus -->
      <div
        class="panel service-panel"
        style:background={gradientCss(currentService.gradient)}
      >
        <div class="panel-header between">
          <button class="back-btn" onclick={openSearchTab}>←</button>
          <span class="panel-title">{currentService.service}</span>
        </div>

        <div class="list-scroll">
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
                  onclick={() => (expandedId = acc.id)}
                  onkeydown={(e) => e.key === "Enter" && (expandedId = acc.id)}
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
                      <span class="acc-user">{acc.username || "(no login)"}</span>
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
    {:else if tab === "add"}
      <!-- Add / Edit Account -->
      <div class="panel form-panel">
        <div class="panel-header between">
          <button class="back-btn" onclick={openSearchTab}>←</button>
          <span class="panel-title">{editingAccountId ? "Edit Account" : "New Account"}</span>
        </div>

        <form class="form-scroll" onsubmit={handleSaveAccount}>
          <label class="form-group">
            <span>Service</span>
            <input class="field-input" placeholder="Steam, Google, Figma..." bind:value={formService} />
          </label>

          <label class="form-group">
            <span>Email / Login</span>
            <input class="field-input" placeholder="example@gmail.com" bind:value={formUsername} />
          </label>

          <div class="form-group">
            <span>Password</span>
            <div class="input-with-action">
              <input
                class="field-input"
                type={formShowPassword ? "text" : "password"}
                placeholder="Password"
                bind:value={formPassword}
              />
              <button
                type="button"
                class="mini-btn"
                onclick={() => (formShowPassword = !formShowPassword)}
              >
                {formShowPassword ? "Hide" : "Show"}
              </button>
              <button type="button" class="mini-btn" onclick={handleGeneratePassword}>
                Gen
              </button>
            </div>
          </div>

          <label class="form-group">
            <span>2FA Secret or Google Auth URI (optional)</span>
            <input
              class="field-input"
              placeholder="Base32 key, otpauth:// or otpauth-migration://"
              bind:value={formTotpInput}
            />
          </label>

          <label class="form-group">
            <span>Notes</span>
            <textarea class="field-input area" rows="3" placeholder="Optional notes..." bind:value={formNotes}></textarea>
          </label>

          {#if formError}
            <div class="error-text">{formError}</div>
          {/if}

          <button class="primary-btn" type="submit">
            {editingAccountId ? "Save Changes" : "Save Account"}
          </button>

          {#if editingAccountId}
            <button type="button" class="danger-btn" onclick={handleDeleteAccount}>
              Delete Account
            </button>
          {/if}
        </form>
      </div>
    {:else if tab === "audit"}
      <!-- Book Tab: Security & Password Breach Audit -->
      <div class="panel audit-panel">
        <div class="panel-header">
          <span class="panel-title">Security Check</span>
        </div>

        <div class="list-scroll">
          {#if auditReport}
            <div class="audit-stats">
              <div class="stat-pill">
                <span class="stat-num" class:bad={auditReport.breached_count > 0}>
                  {auditReport.breached_count}
                </span>
                <span class="stat-lbl">Leaked</span>
              </div>
              <div class="stat-pill">
                <span class="stat-num" class:warn={auditReport.weak_count > 0}>
                  {auditReport.weak_count}
                </span>
                <span class="stat-lbl">Weak</span>
              </div>
              <div class="stat-pill">
                <span class="stat-num" class:warn={auditReport.reused_count > 0}>
                  {auditReport.reused_count}
                </span>
                <span class="stat-lbl">Reused</span>
              </div>
              <div class="stat-pill">
                <span class="stat-num">{auditReport.missing_2fa_count}</span>
                <span class="stat-lbl">No 2FA</span>
              </div>
            </div>

            <button class="primary-btn" onclick={runHibpCheck} disabled={breachChecking}>
              {breachChecking ? "Checking HIBP (k-Anonymity)..." : "Check Password Leaks Online"}
            </button>
            <p class="hint-text">
              Uses Have I Been Pwned k-Anonymity: only the first 5 SHA-1 characters are sent. Passwords never leave your device.
            </p>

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
                  <div class="acc-user">{item.username || "(no login)"}</div>
                </div>
                <div class="badges">
                  {#if (item.breach_count ?? 0) > 0}
                    <span class="badge danger">Leaked ×{item.breach_count}</span>
                  {/if}
                  {#if item.is_reused}
                    <span class="badge warn">Reused</span>
                  {/if}
                  {#if item.is_weak}
                    <span class="badge warn">Weak</span>
                  {/if}
                </div>
              </button>
            {/each}
          {/if}
        </div>
      </div>
    {:else if tab === "settings"}
      <!-- Settings: QR Wi-Fi Sync + Export/Import + Lock -->
      <div class="panel settings-panel">
        <div class="panel-header between">
          <button class="back-btn" onclick={openSearchTab}>←</button>
          <span class="panel-title">Settings</span>
        </div>

        <div class="list-scroll">
          <section class="settings-card">
            <h3>QR + Local Wi-Fi Sync</h3>
            <p class="hint-text">
              Send your encrypted vault directly to your phone over local Wi-Fi without cloud servers.
            </p>

            {#if !syncSession}
              <button class="primary-btn" onclick={startSyncSend}>Show Sync QR</button>
            {:else}
              <div class="qr-box">
                {@html syncSession.qr_svg}
              </div>
              <button class="mini-btn full" onclick={stopSyncSend}>Stop Sync Server</button>
            {/if}

            <div class="input-with-action" style="margin-top: 10px;">
              <input
                class="field-input"
                placeholder="Paste passy-sync:// URI"
                bind:value={syncUriInput}
              />
              <button class="mini-btn" onclick={handleSyncReceive}>Pull</button>
            </div>
            {#if syncStatus}
              <div class="hint-text">{syncStatus}</div>
            {/if}
          </section>

          <section class="settings-card">
            <h3>Export / Import</h3>
            <input
              class="field-input"
              type="password"
              placeholder="Backup password (for encrypted)"
              bind:value={transferPassword}
            />
            <textarea
              class="field-input area"
              rows="3"
              placeholder="Paste encrypted backup, Passy JSON, or Bitwarden JSON..."
              bind:value={transferPayload}
            ></textarea>
            <div class="btn-row">
              <button class="mini-btn" onclick={handleExportEncrypted}>Export .passy</button>
              <button class="mini-btn" onclick={handleImportEncrypted}>Import .passy</button>
            </div>
            <div class="btn-row">
              <button class="mini-btn" onclick={handleExportJson}>Export JSON</button>
              <button class="mini-btn" onclick={handleImportJson}>Import JSON</button>
            </div>
            {#if transferStatus}
              <div class="hint-text">{transferStatus}</div>
            {/if}
          </section>

          {#if biometricAvailable}
            <section class="settings-card">
              <h3>Fingerprint Unlock</h3>
              <p class="hint-text">
                {status.biometric_enrolled
                  ? "Fingerprint unlock is active. Passy will prompt for your fingerprint instead of the master password."
                  : "Use your device fingerprint to unlock Passy quickly without typing your master password."}
              </p>
              {#if status.biometric_enrolled}
                <button
                  class="mini-btn full"
                  type="button"
                  onclick={handleDisableBiometric}
                  disabled={biometricBusy}
                >
                  Disable Fingerprint Unlock
                </button>
              {:else}
                <button
                  class="primary-btn"
                  type="button"
                  onclick={handleEnableBiometric}
                  disabled={biometricBusy}
                >
                  Enable Fingerprint Unlock
                </button>
              {/if}
            </section>
          {/if}

          <section class="settings-card">
            <div class="meta-row">
              <span>Quick Hotkey (Windows)</span>
              <strong>{status.hotkey}</strong>
            </div>
            <button class="danger-btn" onclick={handleLock}>Lock Vault</button>
          </section>
        </div>
      </div>
    {/if}
  </main>

  <!-- Bottom Navigation Bar (matches Figma: Search, +, Book) -->
  {#if status?.unlocked}
    <nav class="bottom-nav">
      <button
        class="nav-btn"
        class:active={tab === "search" || tab === "service"}
        aria-label="Search"
        onclick={openSearchTab}
      >
        <svg viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="currentColor" stroke-width="2.4">
          <circle cx="11" cy="11" r="7" />
          <path d="m20 20-3.5-3.5" />
        </svg>
      </button>

      <button
        class="nav-btn"
        class:active={tab === "add"}
        aria-label="Add account"
        onclick={() => openAddForm(tab === "service" && currentService ? currentService.service : "")}
      >
        <svg viewBox="0 0 24 24" width="26" height="26" fill="currentColor">
          <path d="M12 2a10 10 0 1 0 10 10A10 10 0 0 0 12 2Zm5 11h-4v4h-2v-4H7v-2h4V7h2v4h4Z" />
        </svg>
      </button>

      <button
        class="nav-btn"
        class:active={tab === "audit"}
        aria-label="Security audit"
        onclick={openAuditTab}
      >
        <svg viewBox="0 0 24 24" width="24" height="24" fill="currentColor">
          <path d="M21 5c-1.11-.35-2.33-.5-3.5-.5-1.95 0-4.05.4-5.5 1.5-1.45-1.1-3.55-1.5-5.5-1.5S2.45 4.9 1 6v14.65c0 .25.25.5.5.5.1 0 .15-.05.25-.05C3.1 20.45 5.05 20 6.5 20c1.95 0 4.05.4 5.5 1.5 1.35-.85 3.8-1.5 5.5-1.5 1.65 0 3.35.3 4.75 1.05.1.05.15.05.25.05.25 0 .5-.25.5-.5V6c-.6-.45-1.25-.75-2-1Zm0 13.5c-1.1-.35-2.3-.5-3.5-.5-1.7 0-4.15.65-5.5 1.5V8c1.35-.85 3.8-1.5 5.5-1.5 1.2 0 2.4.15 3.5.5v11.5Z" />
        </svg>
      </button>
    </nav>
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
    padding-top: max(env(safe-area-inset-top, 0px), 40px);
    padding-bottom: max(env(safe-area-inset-bottom, 0px), 18px);
  }

  .topbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 2px 8px;
    min-height: 36px;
  }

  .brand {
    font-size: 20px;
    font-weight: 600;
    letter-spacing: -0.02em;
    color: var(--text-primary);
  }

  .icon-btn {
    color: var(--text-primary);
    opacity: 0.85;
    padding: 6px;
    border-radius: 10px;
    transition: opacity 0.15s, transform 0.15s;
  }
  .icon-btn:hover,
  .icon-btn.active {
    opacity: 1;
    background: rgba(255, 255, 255, 0.08);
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
    border-radius: var(--radius-panel);
    padding: 14px 12px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    overflow: hidden;
    background: linear-gradient(160deg, #272834 0%, #191a22 55%, #121318 100%);
  }

  .search-panel {
    background: linear-gradient(170deg, #b86c6c 0%, #7d8997 52%, #6da89b 100%);
  }

  .auth-panel {
    background: linear-gradient(160deg, #5e66a8 0%, #2a2c3d 55%, #16161c 100%);
  }

  .audit-panel {
    background: linear-gradient(165deg, #3e6b78 0%, #263140 55%, #14161d 100%);
  }

  .panel-header {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    padding: 0 4px;
  }
  .panel-header.between {
    justify-content: space-between;
  }

  .panel-title {
    font-size: 18px;
    font-weight: 500;
    color: #ffffff;
    text-shadow: 0 1px 8px rgba(0, 0, 0, 0.25);
  }

  .back-btn {
    font-size: 18px;
    color: #fff;
    padding: 4px 10px;
    border-radius: 10px;
    background: rgba(0, 0, 0, 0.25);
  }

  .search-box {
    display: flex;
    align-items: center;
    background: var(--bg-input);
    border-radius: 16px;
    padding: 6px 8px 6px 14px;
    gap: 8px;
  }

  .search-input {
    flex: 1;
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
    width: 44px;
    height: 30px;
    border-radius: 12px;
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-primary);
  }

  .service-grid {
    flex: 1;
    overflow-y: auto;
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: 10px;
    align-content: start;
  }

  .service-tile {
    height: 82px;
    border-radius: var(--radius-card);
    background: var(--bg-card);
    color: var(--text-primary);
    font-size: 17px;
    font-weight: 500;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 4px;
    position: relative;
    transition: transform 0.12s ease, background 0.12s ease;
  }
  .service-tile:hover {
    background: var(--bg-card-hover);
  }
  .service-tile:active {
    transform: scale(0.97);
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
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding-right: 2px;
  }

  .account-card {
    background: rgba(20, 20, 23, 0.94);
    border-radius: var(--radius-card);
    padding: 14px 16px;
    transition: filter 0.2s ease, opacity 0.2s ease, transform 0.15s ease;
  }

  .account-card.blurred {
    filter: blur(5px);
    opacity: 0.6;
  }

  .account-card.compact {
    display: flex;
    align-items: center;
    justify-content: space-between;
    text-align: left;
    width: 100%;
  }

  .card-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    cursor: pointer;
  }

  .acc-main {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }

  .acc-service-tag {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .acc-user {
    font-size: 15px;
    font-weight: 500;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .acc-date {
    font-size: 11px;
    color: var(--text-muted);
  }

  .edit-icon {
    color: var(--text-secondary);
    padding: 6px;
    border-radius: 8px;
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
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 3px;
    text-align: left;
    padding: 6px 8px;
    margin: -6px -8px;
    border-radius: 10px;
    transition: background 0.15s ease;
  }
  .tap-field:hover {
    background: rgba(255, 255, 255, 0.05);
  }
  .tap-field.copied {
    background: rgba(103, 197, 135, 0.16);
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
  }

  .collapse-btn {
    align-self: flex-end;
    font-size: 12px;
    color: var(--text-muted);
    padding: 4px 8px;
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
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: 12px;
    padding: 11px 13px;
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
    padding: 12px;
    border-radius: 14px;
    background: #ffffff;
    color: #0b0b0d;
    font-weight: 600;
    font-size: 14px;
  }
  .primary-btn:disabled {
    opacity: 0.6;
  }

  .danger-btn {
    width: 100%;
    padding: 11px;
    border-radius: 14px;
    background: rgba(240, 106, 106, 0.16);
    color: var(--danger);
    font-weight: 500;
    font-size: 14px;
  }

  .mini-btn {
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

  .btn-row {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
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
    width: 80%;
  }

  .audit-stats {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 8px;
  }

  .stat-pill {
    background: var(--bg-card);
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
    background: rgba(240, 106, 106, 0.2);
    color: var(--danger);
  }
  .badge.warn {
    background: rgba(232, 176, 92, 0.2);
    color: var(--warn);
  }

  .settings-card {
    background: var(--bg-card);
    border-radius: var(--radius-card);
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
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
    grid-template-columns: repeat(3, 1fr);
    align-items: center;
    padding: 4px 12px 2px;
  }

  .nav-btn {
    display: grid;
    place-items: center;
    padding: 10px;
    color: var(--text-muted);
    border-radius: 14px;
    transition: color 0.15s, background 0.15s;
  }
  .nav-btn.active,
  .nav-btn:hover {
    color: #ffffff;
  }

  .toast {
    position: fixed;
    bottom: 72px;
    left: 50%;
    transform: translateX(-50%);
    background: rgba(20, 20, 24, 0.96);
    border: 1px solid var(--border-subtle);
    color: #fff;
    padding: 8px 14px;
    border-radius: 99px;
    font-size: 13px;
    pointer-events: none;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.45);
  }

  .biometric-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    width: 100%;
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
    background: rgba(14, 14, 18, 0.78);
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

  .mini-btn.accent {
    background: #ffffff;
    color: #111114;
    font-weight: 600;
  }
</style>
