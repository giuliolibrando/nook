<script lang="ts">
  import { onMount } from "svelte";
  import {
    listKeybindings,
    resetAllKeybindings,
    setKeybindingOverride,
  } from "../../lib/api";
  import { store } from "../../lib/stores.svelte";
  import type { KeybindingGroupDto, SettingsDto } from "../../lib/types";
  import ToggleSwitch from "./ToggleSwitch.svelte";

  interface Props {
    draft: SettingsDto;
    oncommit: () => void;
  }

  let { draft = $bindable(), oncommit }: Props = $props();

  let groups = $state<KeybindingGroupDto[]>([]);
  let loading = $state(true);
  let openGroupId = $state<string | null>(null);
  let recordingAction = $state<string | null>(null);

  onMount(() => {
    void loadBindings();
  });

  async function loadBindings(): Promise<void> {
    loading = true;
    try {
      groups = await listKeybindings();
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      loading = false;
    }
  }

  function formatAccel(raw: string): string {
    return raw
      .split("|")[0]
      .replace(/<Primary>/gi, store.platform === "macos" ? "⌘" : "Ctrl+")
      .replace(/<Control>/gi, "Ctrl+")
      .replace(/<Shift>/gi, "Shift+")
      .replace(/<Alt>/gi, store.platform === "macos" ? "⌥" : "Alt+")
      .replace(/<Super>/gi, "⌘");
  }

  function keyboardEventToAccel(e: KeyboardEvent): string | null {
    if (["Control", "Shift", "Alt", "Meta"].includes(e.key)) return null;
    const parts: string[] = [];
    if (e.ctrlKey || e.metaKey) parts.push("<Control>");
    if (e.shiftKey) parts.push("<Shift>");
    if (e.altKey) parts.push("<Alt>");
    const key = e.key.length === 1 ? e.key.toLowerCase() : e.key;
    parts.push(key);
    return parts.join("");
  }

  async function handleRecordKeydown(e: KeyboardEvent, action: string): Promise<void> {
    if (recordingAction !== action) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") {
      recordingAction = null;
      return;
    }
    const accel = keyboardEventToAccel(e);
    if (!accel) return;
    recordingAction = null;
    try {
      groups = await setKeybindingOverride(action, accel);
      store.showToast("Shortcut updated");
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  async function resetBinding(action: string): Promise<void> {
    try {
      groups = await setKeybindingOverride(action, null);
      store.showToast("Shortcut reset to default");
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  async function resetAll(): Promise<void> {
    try {
      groups = await resetAllKeybindings();
      store.showToast("All keybindings reset to defaults");
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  const hasAnyOverride = $derived(
    groups.some((g) => g.items.some((item) => item.is_overridden)),
  );
</script>

<div class="sec-head">
  <div>
    <h3>Shortcuts</h3>
    <p class="sec-sub">Keyboard shortcuts and remote passthrough behavior</p>
  </div>
</div>

<div class="s-card">
  <div class="s-card-title">Remote Passthrough</div>

  <div class="s-row">
    <div class="s-meta">
      <strong>Send terminal control shortcuts to the session</strong>
      <span>While a terminal or remote viewer is focused, let Ctrl+F/P/N and similar chords reach the session instead of the app</span>
    </div>
    <ToggleSwitch
      bind:checked={draft.ui_terminal_passthrough_ctrl}
      ariaLabel="Send terminal control shortcuts to the session"
      onchange={oncommit}
    />
  </div>

  <div class="s-row">
    <div class="s-meta">
      <strong>Remember keyboard passthrough</strong>
      <span>Restore the passthrough state (Ctrl+Shift+Backspace) on the next start</span>
    </div>
    <ToggleSwitch
      bind:checked={draft.ui_keyboard_passthrough}
      ariaLabel="Remember keyboard passthrough"
      onchange={oncommit}
    />
  </div>

  <div class="s-row">
    <div class="s-meta">
      <strong>Auto-capture shortcuts in remote desktop</strong>
      <span>Forward Alt+Tab, Super and other desktop shortcuts to Windows RDP and VNC sessions while focused</span>
    </div>
    <ToggleSwitch
      bind:checked={draft.ui_remote_desktop_auto_capture_shortcuts}
      ariaLabel="Auto-capture shortcuts in remote desktop"
      onchange={oncommit}
    />
  </div>
</div>

<div class="s-card">
  <div class="s-card-header-bar">
    <div class="s-card-title">Keybindings</div>
    {#if hasAnyOverride}
      <button type="button" class="s-btn-subtle" onclick={() => void resetAll()}>
        Reset All
      </button>
    {/if}
  </div>

  {#if loading}
    <div class="s-empty">Loading keybindings…</div>
  {:else}
    <div class="kb-accordion-list">
      {#each groups as group (group.id)}
        <div class={["kb-group", openGroupId === group.id && "open"]}>
          <button
            type="button"
            class="kb-group-trigger"
            onclick={() => (openGroupId = openGroupId === group.id ? null : group.id)}
          >
            <span class="kb-group-icon" aria-hidden="true">
              {#if group.id === "application"}
                <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                  <rect x="2.5" y="2.5" width="4.5" height="4.5" rx="1" />
                  <rect x="9" y="2.5" width="4.5" height="4.5" rx="1" />
                  <rect x="2.5" y="9" width="4.5" height="4.5" rx="1" />
                  <rect x="9" y="9" width="4.5" height="4.5" rx="1" />
                </svg>
              {:else if group.id === "connections"}
                <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                  <path d="M5.5 10.5 10.5 5.5M6.5 4.5l1.5-1.5a2.1 2.1 0 0 1 3 3L9.5 7.5M9.5 11.5L8 13a2.1 2.1 0 0 1-3-3l1.5-1.5" />
                </svg>
              {:else if group.id === "navigation"}
                <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                  <circle cx="8" cy="8" r="5.5" />
                  <path d="m6.2 9.8 1-3.6 3.6-1-1 3.6-3.6 1Z" />
                </svg>
              {:else if group.id === "terminal"}
                <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                  <rect x="2" y="3" width="12" height="10" rx="1.8" />
                  <path d="m4.8 6.5 2 1.7-2 1.7M8.3 9.9h2.6" />
                </svg>
              {:else if group.id === "split_view"}
                <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                  <rect x="2" y="2.5" width="12" height="11" rx="1.8" />
                  <path d="M8 2.5v11" />
                </svg>
              {:else}
                <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                  <rect x="2" y="2.5" width="12" height="11" rx="1.8" />
                  <path d="M2 6h12M6 6v7.5" />
                </svg>
              {/if}
            </span>
            <span class="kb-group-text">
              <strong>{group.label}</strong>
              <span>{group.subtitle}</span>
            </span>
            <svg class="kb-chevron" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5">
              <path d="m4.5 6.5 3.5 3.5 3.5-3.5" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
          </button>

          {#if openGroupId === group.id}
            <div class="kb-items">
              {#each group.items as item (item.action)}
                <div class="kb-item">
                  <span class="kb-item-label">{item.label}</span>
                  <div class="kb-item-actions">
                    <button
                      type="button"
                      class={["kb-pill", recordingAction === item.action && "recording"]}
                      onclick={() =>
                        (recordingAction = recordingAction === item.action ? null : item.action)}
                      onkeydown={(e) => void handleRecordKeydown(e, item.action)}
                    >
                      {recordingAction === item.action
                        ? "Press keys… (Esc)"
                        : formatAccel(item.current_accel)}
                    </button>
                    {#if item.is_overridden}
                      <button
                        type="button"
                        class="kb-reset"
                        title="Reset to default"
                        onclick={() => void resetBinding(item.action)}
                      >
                        ↺
                      </button>
                    {/if}
                  </div>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .kb-accordion-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 4px 16px 14px;
  }

  .kb-group {
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    background: var(--bg-app);
    overflow: hidden;
  }

  .kb-group-trigger {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px 14px;
    text-align: left;
    transition: background-color 120ms ease;
  }

  .kb-group-trigger:hover {
    background: var(--bg-hover);
  }

  .kb-group-icon {
    width: 18px;
    height: 18px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .kb-group-icon svg {
    width: 16px;
    height: 16px;
  }

  .kb-group-text {
    flex: 1;
    min-width: 0;
  }

  .kb-group-text strong {
    display: block;
    font-size: 13px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .kb-group-text span {
    display: block;
    font-size: 11.5px;
    color: var(--text-muted);
    margin-top: 1px;
  }

  .kb-chevron {
    width: 15px;
    height: 15px;
    color: var(--text-muted);
    flex-shrink: 0;
    transition: transform 140ms ease;
  }

  .kb-group.open .kb-chevron {
    transform: rotate(180deg);
  }

  .kb-items {
    border-top: 1px solid var(--border-subtle);
    padding: 4px 14px 8px;
  }

  .kb-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 0;
    border-top: 1px solid rgba(255, 255, 255, 0.04);
  }

  .kb-item:first-child {
    border-top: none;
  }

  .kb-item-label {
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .kb-item-actions {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .kb-pill {
    font-family: var(--font-mono);
    font-size: 11.5px;
    padding: 4px 9px;
    border-radius: 5px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
  }

  .kb-pill.recording {
    border-color: var(--accent-blue);
    color: var(--accent-blue);
    background: rgba(47, 109, 246, 0.12);
  }

  .kb-reset {
    width: 24px;
    height: 24px;
    border-radius: 5px;
    color: var(--text-muted);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .kb-reset:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }
</style>
