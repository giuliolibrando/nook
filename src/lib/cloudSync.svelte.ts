/** Sync with the user's other computers through a shared folder. The work is in `cloud_sync`. */
import { invokeWhenOpen } from "./appLock.svelte";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { isTauriRuntime } from "./api";
import { BackendError, tr, trBackend } from "./i18n.svelte";
import { store } from "./stores.svelte";

export interface AutomaticCommand {
  when: "before_connect" | "after_disconnect" | "password" | "folder" | "connect" | "share" | "login" | "reply" | "variables" | "log" | "host" | "script" | "terminal" | "vault";
  command: string;
}

export interface SyncStatus {
  enabled: boolean;
  folder: string | null;
  device_name: string;
  with_settings: boolean;
  trust_commands: boolean;
  /** Whether Nook syncs by itself, or only when the user asks. */
  automatic: boolean;
  passwords: boolean;
  /** Whether the default vault is one whose passwords Nook can send. */
  passwords_available: boolean;
  /** Whether another computer sends passwords already. */
  passwords_shared: boolean;
  default_vault: string;
  /** Times are in microseconds since 1970. */
  last_sync: number | null;
  last_change: {
    at: number;
    changes: { added: string[]; updated: string[]; deleted: string[] };
    backup: string;
  } | null;
  problem: string | null;
  notes: string[];
  waiting: { key: string; name: string; commands: AutomaticCommand[] }[];
  devices: { name: string; written_at: number; this: boolean }[];
  missing_vaults: {
    id: string;
    name: string;
    backend_label: string;
    place: string | null;
    connections: number;
  }[];
  missing_keys: string[];
  /** Items missing here that are not deleted elsewhere until the user says so. */
  deletions: number;
}

export interface FolderPreview {
  folder: string;
  devices: string[];
  connections: number;
  passwords: boolean;
  unreadable: number;
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invokeWhenOpen<T>(command, args);
  } catch (err) {
    throw typeof err === "string" ? new BackendError(trBackend(err), err) : err;
  }
}

class CloudSyncStore {
  status = $state<SyncStatus | null>(null);
  busy = $state(false);
  /** Files changed since the last sync. */
  due = $state(false);

  async load(): Promise<void> {
    if (!isTauriRuntime()) return;
    this.status = await call<SyncStatus>("cloud_sync_status_cmd");
  }

  look(folder: string): Promise<FolderPreview> {
    return call("cloud_sync_look_cmd", { folder });
  }

  /** Runs `work` alone; an error is shown. Returns whether it worked. */
  private async act(work: () => Promise<SyncStatus>): Promise<boolean> {
    if (this.busy) return false;
    this.busy = true;
    try {
      this.status = await work();
      return true;
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
      return false;
    } finally {
      this.busy = false;
    }
  }

  start(folder: string, deviceName: string, withSettings: boolean, automatic: boolean): Promise<boolean> {
    return this.act(() => call("cloud_sync_start_cmd", { folder, deviceName, withSettings, automatic }));
  }

  sync(deletions: "ask" | "confirm" | "bring_back" = "ask"): Promise<boolean> {
    return this.act(() => call("cloud_sync_run_cmd", { deletions }));
  }

  configure(change: Partial<Pick<SyncStatus, "device_name" | "with_settings" | "trust_commands" | "automatic">>): Promise<boolean> {
    const now = { ...this.status, ...change };
    return this.act(() =>
      call("cloud_sync_configure_cmd", {
        deviceName: now.device_name,
        withSettings: now.with_settings,
        trustCommands: now.trust_commands,
        automatic: now.automatic,
      }),
    );
  }

  stop(removeFile: boolean): Promise<boolean> {
    return this.act(() => call("cloud_sync_stop_cmd", { removeFile }));
  }

  allow(keys: string[]): Promise<boolean> {
    return this.act(() => call("cloud_sync_allow_cmd", { keys }));
  }

  addVault(id: string): Promise<boolean> {
    return this.act(async () => {
      const status = await call<SyncStatus>("cloud_sync_add_vault_cmd", { id });
      await store.loadVaultStatus();
      return status;
    });
  }

  passwordsOn(passphrase: string, remember: boolean): Promise<boolean> {
    return this.act(async () => {
      const [kept, status] = await call<[string[], SyncStatus]>("cloud_sync_passwords_on_cmd", {
        passphrase,
        remember,
      });
      if (kept.length > 0) {
        store.showToast(
          tr("Other computers had a different password, which is used now, for: {names}. The ones from this computer are still in the previous vault.", {
            names: kept.join(", "),
          }),
        );
      }
      return status;
    });
  }

  passwordsOff(): Promise<boolean> {
    return this.act(() => call("cloud_sync_passwords_off_cmd"));
  }

  /** Syncs without the user having asked, and tells them only what needs them. */
  async runDue(): Promise<void> {
    if (this.busy) return;
    this.due = false;
    const before = this.status;
    if (!(await this.sync())) return;
    const now = this.status;
    if (!now) return;
    if (now.problem && now.problem !== before?.problem) {
      store.showToast(tr("Sync: {problem}", { problem: trBackend(now.problem) }), "error");
    } else if (
      (now.deletions > 0 && !before?.deletions) ||
      now.waiting.some((w) => !before?.waiting.some((b) => b.key === w.key))
    ) {
      store.showToast(tr("Sync is waiting for your answer, in Settings under Sync"));
    }
  }

  /** Reads again what a sync may have changed. Sessions that are open are not touched. */
  async reload(): Promise<void> {
    await Promise.all([
      store.loadInventory(),
      store.loadSnippets(),
      store.loadScripts(),
      store.loadSettings(),
      store.loadKeybindings(),
      store.loadWorkspacesFromDisk(),
      store.loadVaultStatus(),
    ]);
  }

  /** Only the main window syncs; every window shows the result. */
  async listen(tabWindow: boolean): Promise<() => void> {
    const window = getCurrentWindow();
    const changed = await window.listen("cloud-sync:changed", () => void this.reload());
    if (tabWindow) return changed;
    const due = await window.listen("cloud-sync:due", () => (this.due = true));
    return () => {
      changed();
      due();
    };
  }
}

export const cloudSync = new CloudSyncStore();
