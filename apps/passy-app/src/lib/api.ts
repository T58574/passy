import { invoke } from "@tauri-apps/api/core";

export type TotpAlgorithm = "SHA1" | "SHA256" | "SHA512";

export interface TotpConfig {
  secret: string;
  digits: number;
  period: number;
  algorithm: TotpAlgorithm;
  issuer?: string | null;
}

export interface Account {
  id: string;
  service: string;
  username: string;
  password: string;
  totp?: TotpConfig | null;
  notes: string;
  created_at: string;
  updated_at: string;
  deleted: boolean;
  totp_only?: boolean;
}

export interface ServiceGradient {
  from: string;
  via: string;
  to: string;
  angle: number;
}

export interface ServiceSummary {
  name: string;
  count: number;
  gradient: ServiceGradient;
}

export interface ServiceView {
  service: string;
  gradient: ServiceGradient;
  accounts: Account[];
}

export interface VaultStatus {
  exists: boolean;
  unlocked: boolean;
  account_count: number;
  vault_path: string;
  hotkey: string;
  biometric_enrolled: boolean;
}

export interface TotpCode {
  code: string;
  remaining_seconds: number;
  period: number;
}

export interface ParsedTotpEntry {
  service: string;
  username: string;
  config: TotpConfig;
}

export interface SyncSessionInfo {
  uri: string;
  qr_svg: string;
  ip: string;
  port: number;
  expires_in_seconds: number;
}

export interface MergeReport {
  added: number;
  updated: number;
  skipped: number;
}

export interface AccountAuditItem {
  account_id: string;
  service: string;
  username: string;
  is_weak: boolean;
  is_reused: boolean;
  missing_2fa: boolean;
  breach_count: number | null;
}

export interface SecurityAuditReport {
  total_accounts: number;
  weak_count: number;
  reused_count: number;
  missing_2fa_count: number;
  breached_count: number;
  items: AccountAuditItem[];
}

export interface NewAccountInput {
  service: string;
  username: string;
  password: string;
  totp?: TotpConfig | null;
  notes: string;
  totp_only?: boolean;
}

export interface UpdateAccountInput extends NewAccountInput {
  id: string;
}

export const api = {
  getStatus: () => invoke<VaultStatus>("get_vault_status"),
  createVault: (masterPassword: string) =>
    invoke<VaultStatus>("create_vault", { masterPassword }),
  unlockVault: (masterPassword: string) =>
    invoke<VaultStatus>("unlock_vault", { masterPassword }),
  lockVault: () => invoke<void>("lock_vault"),
  listServices: () => invoke<ServiceSummary[]>("list_services"),
  listTotpAccounts: () => invoke<Account[]>("list_totp_accounts"),
  getServiceAccounts: (service: string) =>
    invoke<ServiceView>("get_service_accounts", { service }),
  searchAccounts: (query: string) =>
    invoke<Account[]>("search_accounts", { query }),
  addAccount: (input: NewAccountInput) =>
    invoke<Account>("add_account", { input }),
  updateAccount: (input: UpdateAccountInput) =>
    invoke<Account>("update_account", { input }),
  deleteAccount: (id: string) => invoke<void>("delete_account", { id }),
  renameService: (oldName: string, newName: string) =>
    invoke<number>("rename_service", { oldName, newName }),
  deleteService: (service: string) =>
    invoke<number>("delete_service", { service }),
  resetVault: (deleteVaultFile = false) =>
    invoke<VaultStatus>("reset_vault", { deleteVaultFile }),
  generatePassword: (length = 20, includeSymbols = true) =>
    invoke<string>("generate_password", { length, includeSymbols }),
  getTotpCode: (config: TotpConfig) =>
    invoke<TotpCode>("get_totp_code", { config }),
  parseTotpInput: (input: string) =>
    invoke<ParsedTotpEntry[]>("parse_totp_input", { input }),
  importTotpEntries: (input: string) =>
    invoke<number>("import_totp_entries", { input }),
  copySecret: (text: string, clearAfterSecs = 25) =>
    invoke<void>("copy_secret", { text, clearAfterSecs }),
  startWifiSync: (timeoutSecs = 120) =>
    invoke<SyncSessionInfo>("start_wifi_sync", { timeoutSecs }),
  stopWifiSync: () => invoke<void>("stop_wifi_sync"),
  receiveWifiSync: (syncUri: string) =>
    invoke<MergeReport>("receive_wifi_sync", { syncUri }),
  startWifiReceive: (timeoutSecs = 120) =>
    invoke<SyncSessionInfo>("start_wifi_receive", { timeoutSecs }),
  pushWifiSync: (pushUri: string) =>
    invoke<void>("push_wifi_sync", { pushUri }),
  runLocalAudit: () => invoke<SecurityAuditReport>("run_local_audit"),
  checkPasswordBreaches: () =>
    invoke<SecurityAuditReport>("check_password_breaches"),
  exportEncrypted: (exportPassword: string) =>
    invoke<string>("export_vault_encrypted", { exportPassword }),
  importEncrypted: (dataB64: string, importPassword: string) =>
    invoke<MergeReport>("import_vault_encrypted", { dataB64, importPassword }),
  exportJson: () => invoke<string>("export_vault_json"),
  importJson: (jsonStr: string) =>
    invoke<MergeReport>("import_vault_json", { jsonStr }),
  getBiometricSecretForEnroll: () =>
    invoke<string>("get_biometric_secret_for_enroll"),
  saveBiometricBlob: (blob: string) =>
    invoke<void>("save_biometric_blob", { blob }),
  getBiometricBlob: () => invoke<string>("get_biometric_blob"),
  clearBiometricBlob: () => invoke<void>("clear_biometric_blob"),
};

export function gradientCss(g: ServiceGradient): string {
  return [
    `radial-gradient(125% 85% at 14% 4%, ${g.from}cc 0%, transparent 62%)`,
    `radial-gradient(110% 80% at 92% 96%, ${g.via}dd 0%, transparent 64%)`,
    `linear-gradient(${g.angle}deg, ${g.via} 0%, ${g.to} 100%)`,
  ].join(", ");
}

export function formatDate(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  const dd = String(d.getDate()).padStart(2, "0");
  const mm = String(d.getMonth() + 1).padStart(2, "0");
  const yyyy = d.getFullYear();
  return `${dd}.${mm}.${yyyy}`;
}

export function formatTotpCode(code: string): string {
  if (code.length === 6) return `${code.slice(0, 3)} ${code.slice(3)}`;
  if (code.length === 8) return `${code.slice(0, 4)} ${code.slice(4)}`;
  return code;
}
