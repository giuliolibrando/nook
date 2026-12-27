import { invoke as invokeBackend, type InvokeArgs } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { BackendError, trBackend } from "./i18n.svelte";

/** The answer of the backend to a command that has to wait for the lock to open. */
const LOCKED = "Nook is locked";
/** How often a window says that it is being used. */
const ACTIVITY_MS = 10_000;

export interface AppLockStatus {
  enabled: boolean;
  locked: boolean;
  idle_minutes: number;
}

class AppLockStore {
  status = $state<AppLockStatus>({ enabled: false, locked: false, idle_minutes: 0 });
  /** The user wants to quit, and there is no other dialog than the lock to ask. */
  askingToQuit = $state(false);
  private waiting: (() => void)[] = [];
  private reported = 0;

  get locked(): boolean {
    return this.status.locked;
  }

  set(status: AppLockStatus): void {
    this.status = status;
    if (status.locked) return;
    this.askingToQuit = false;
    const waiting = this.waiting;
    this.waiting = [];
    for (const go of waiting) go();
  }

  whenOpen(): Promise<void> {
    if (!this.locked) return Promise.resolve();
    return new Promise((done) => this.waiting.push(done));
  }

  /** Reads the lock and follows it from then on. */
  async start(): Promise<() => void> {
    const stop = await getCurrentWindow().listen<AppLockStatus>("app-lock:changed", ({ payload }) => this.set(payload));
    this.set(await call<AppLockStatus>("app_lock_state_cmd"));
    return stop;
  }

  /** The keyboard or the mouse was used. */
  noteActivity(): void {
    const { enabled, locked, idle_minutes } = this.status;
    const now = Date.now();
    if (!enabled || locked || idle_minutes === 0 || Math.abs(now - this.reported) < ACTIVITY_MS) return;
    this.reported = now;
    void call("note_activity_cmd").catch(() => undefined);
  }

  lock = (): Promise<void> => call("lock_app_cmd");

  unlock = (password: string): Promise<boolean> => call("unlock_app_cmd", { password });

  async turnOn(current: string | null, password: string, idleMinutes: number): Promise<void> {
    this.set(await call("set_app_lock_cmd", { current, password, idleMinutes }));
  }

  async setIdleMinutes(idleMinutes: number): Promise<void> {
    this.set(await call("set_app_lock_idle_cmd", { idleMinutes }));
  }

  async turnOff(current: string): Promise<void> {
    this.set(await call("remove_app_lock_cmd", { current }));
  }
}

export const appLock = new AppLockStore();

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invokeBackend<T>(command, args);
  } catch (err) {
    throw typeof err === "string" ? new BackendError(trBackend(err), err) : err;
  }
}

/** Runs a command of the backend. While the app is locked it waits, and runs when it is open. */
export async function invokeWhenOpen<T>(
  command: string,
  args?: InvokeArgs,
  options?: { headers: Record<string, string> },
): Promise<T> {
  for (;;) {
    try {
      return await invokeBackend<T>(command, args, options);
    } catch (err) {
      if (err !== LOCKED) throw err;
      // The event that says so may still be on its way.
      if (!appLock.locked) appLock.set(await invokeBackend<AppLockStatus>("app_lock_state_cmd"));
      await appLock.whenOpen();
    }
  }
}
