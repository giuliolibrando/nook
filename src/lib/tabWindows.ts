import { emitTo, type UnlistenFn } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import type { AppTab } from "./types";

/** How a terminal looked before it was moved: its output alone does not always tell. */
export interface TerminalViewState {
  cols: number;
  rows: number;
  /** A full-screen program is running. */
  alternate: boolean;
  /** The sequences that turn on the modes of the terminal. */
  modes: string;
}

/** A tab on its way to another window. */
export interface MovedTab {
  tab: AppTab;
  /** Of its terminals, by tab. */
  views: Record<string, TerminalViewState>;
}

/** What a window with moved tabs tells the main one, which asks before quitting. */
export interface TabWindowState {
  tabs: Pick<AppTab, "id" | "kind" | "connectionId" | "status" | "shareMode" | "launch">[];
  live: number;
  unsaved: string[];
}

function currentLabel(): string {
  if (typeof window === "undefined") return "main";
  const internals = (window as { __TAURI_INTERNALS__?: { metadata?: { currentWindow?: { label?: string } } } })
    .__TAURI_INTERNALS__;
  return internals?.metadata?.currentWindow?.label ?? "main";
}

/** Whether this window only has tabs moved out of the main one. */
export function isTabWindow(): boolean {
  return currentLabel().startsWith("tab-");
}

/** Opens a window for a tab and returns its label. */
export function openTabWindow(moved: MovedTab): Promise<string> {
  return invoke<string>("open_tab_window_cmd", { title: moved.tab.title, tab: JSON.stringify(moved) });
}

/** The tab this window was opened for. */
export async function takeMovedTab(): Promise<MovedTab | null> {
  const json = await invoke<string | null>("take_moved_tab_cmd");
  return json ? (JSON.parse(json) as MovedTab) : null;
}

export function focusWindow(label: string): Promise<void> {
  return invoke("focus_window_cmd", { label });
}

export async function returnTab(moved: MovedTab): Promise<void> {
  await emitTo("main", "tab-window:returned", moved);
  await focusWindow("main");
}

export async function reportTabWindow(state: TabWindowState): Promise<void> {
  await emitTo("main", "tab-window:state", { label: currentLabel(), state });
}

/** Listens to the windows with moved tabs, in the main one. */
export async function onTabWindows(handlers: {
  state: (label: string, state: TabWindowState) => void;
  returned: (moved: MovedTab) => void;
  closed: (label: string) => void;
}): Promise<UnlistenFn[]> {
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  const main = getCurrentWindow();
  return Promise.all([
    main.listen<{ label: string; state: TabWindowState }>("tab-window:state", ({ payload }) =>
      handlers.state(payload.label, payload.state),
    ),
    main.listen<MovedTab>("tab-window:returned", ({ payload }) => handlers.returned(payload)),
    main.listen<string>("tab-window:closed", ({ payload }) => handlers.closed(payload)),
  ]);
}
