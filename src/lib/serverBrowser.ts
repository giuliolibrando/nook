import { invoke } from "@tauri-apps/api/core";
import type { UnlistenFn } from "@tauri-apps/api/event";

/** What the bar of a window that browses through a server shows. */
export interface ServerBrowserState {
  connection_id: string;
  url: string;
  loading: boolean;
  can_go_back: boolean;
  can_go_forward: boolean;
  failure: { kind: "timeout" | "certificate" | "unreachable" | "port"; host: string } | null;
  certificate: { host: string; fingerprint: string; previous: string | null } | null;
  login: { host: string; refused: boolean } | null;
  download: { name: string; folder: string; done: boolean; failed: boolean } | null;
  tunnel_closed: boolean;
}

export type ServerBrowserStep = "back" | "forward" | "reload" | "stop";

/** Whether this page is the bar of such a window, and not the app. */
export function isServerBrowserBar(): boolean {
  const internals = (window as { __TAURI_INTERNALS__?: { metadata?: { currentWebview?: { label?: string } } } })
    .__TAURI_INTERNALS__;
  return internals?.metadata?.currentWebview?.label?.startsWith("browse-bar-") ?? false;
}

// For the main window.

/** Opens a window that browses through the proxy on `socksPort`, and returns its label. */
export function openServerBrowser(
  connectionId: string,
  title: string,
  cancelLabel: string,
  socksPort: number,
): Promise<string> {
  return invoke<string>("open_server_browser_cmd", { connectionId, title, cancelLabel, socksPort });
}

export function focusServerBrowser(label: string): Promise<void> {
  return invoke("focus_server_browser_cmd", { label });
}

export function closeServerBrowser(label: string): Promise<void> {
  return invoke("close_server_browser_cmd", { label });
}

export function setServerBrowserTunnel(label: string, open: boolean): Promise<void> {
  return invoke("server_browser_tunnel_cmd", { label, open });
}

export async function onServerBrowserClosed(handler: (label: string) => void): Promise<UnlistenFn> {
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  return getCurrentWindow().listen<string>("server-browser:closed", ({ payload }) => handler(payload));
}

// For the bar.

export async function onServerBrowserState(
  handler: (state: ServerBrowserState) => void,
): Promise<UnlistenFn> {
  const { getCurrentWebview } = await import("@tauri-apps/api/webview");
  return getCurrentWebview().listen<ServerBrowserState>("server-browser:state", ({ payload }) =>
    handler(payload),
  );
}

export function getServerBrowserState(): Promise<ServerBrowserState> {
  return invoke<ServerBrowserState>("server_browser_state_cmd");
}

export function browseTo(address: string): Promise<void> {
  return invoke("server_browser_go_cmd", { address });
}

export function browseStep(step: ServerBrowserStep): Promise<void> {
  return invoke("server_browser_step_cmd", { step });
}

export function trustCertificate(host: string, fingerprint: string): Promise<void> {
  return invoke("server_browser_trust_cmd", { host, fingerprint });
}

export function logIn(host: string, user: string, password: string): Promise<void> {
  return invoke("server_browser_login_cmd", { host, user, password });
}

export function setBarHeight(height: number): Promise<void> {
  return invoke("server_browser_bar_height_cmd", { height });
}

const MAX_RECENT = 12;
const recentKey = (connectionId: string): string => `nook.browse.${connectionId}`;

/** The addresses opened before through a server, the last one first. */
export function recentAddresses(connectionId: string): string[] {
  try {
    const stored: unknown = JSON.parse(localStorage.getItem(recentKey(connectionId)) ?? "[]");
    return Array.isArray(stored) ? stored.filter((a): a is string => typeof a === "string") : [];
  } catch {
    return [];
  }
}

export function rememberAddress(connectionId: string, address: string): void {
  try {
    const url = new URL(address);
    // The rest may hold a token or a password.
    const kept = `${url.origin}${url.pathname}`;
    const recent = [kept, ...recentAddresses(connectionId).filter((a) => a !== kept)];
    localStorage.setItem(recentKey(connectionId), JSON.stringify(recent.slice(0, MAX_RECENT)));
  } catch {
    // Not an address, or no storage.
  }
}
