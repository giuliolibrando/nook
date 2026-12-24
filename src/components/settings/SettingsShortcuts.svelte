<script lang="ts">
  import { tr } from "../../lib/i18n.svelte";
  import { onMount } from "svelte";
  import {
    resetAllKeybindings,
    setKeybindingOverride,
  } from "../../lib/api";
  import { accelProblem, formatAccel, recordAccel } from "../../lib/shortcuts";
  import { store } from "../../lib/stores.svelte";
  import type { SettingsDto } from "../../lib/types";
  import ToggleSwitch from "./ToggleSwitch.svelte";

  interface Props {
    draft: SettingsDto;
    oncommit: () => void;
    openGroupId?: string | null;
  }

  let { draft = $bindable(), oncommit, openGroupId = $bindable(null) }: Props = $props();

  let loading = $state(true);
  let recordingAction = $state<string | null>(null);

  const isMac = $derived(store.platform === "macos");

  onMount(() => {
    void loadBindings();
  });

  async function loadBindings(): Promise<void> {
    await store.loadKeybindings();
    loading = false;
  }

  async function handleRecordKeydown(e: KeyboardEvent, action: string): Promise<void> {
    if (recordingAction !== action) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") {
      recordingAction = null;
      return;
    }
    const accel = recordAccel(e, isMac);
    if (!accel) return;
    recordingAction = null;
    const problem = accelProblem(store.keybindings, action, accel, isMac);
    if (problem) {
      store.showToast(problem, "error");
      return;
    }
    try {
      store.keybindings = await setKeybindingOverride(action, accel);
      store.showToast(tr("Shortcut updated"));
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  async function resetBinding(action: string, defaultAccel: string): Promise<void> {
    const problem = accelProblem(store.keybindings, action, defaultAccel, isMac);
    if (problem) {
      store.showToast(problem, "error");
      return;
    }
    try {
      store.keybindings = await setKeybindingOverride(action, null);
      store.showToast(tr("Shortcut reset to default"));
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  async function resetAll(): Promise<void> {
    try {
      store.keybindings = await resetAllKeybindings();
      store.showToast(tr("All keybindings reset to defaults"));
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }

  const hasAnyOverride = $derived(
    store.keybindings.some((g) => g.items.some((item) => item.is_overridden)),
  );
</script>

<div class="sec-head">
  <div>
    <h3>{tr("Shortcuts")}</h3>
    <p class="sec-sub">{tr("Keyboard shortcuts of the app and of the sessions")}</p>
  </div>
</div>

<div class="s-card">
  <div class="s-card-title">{tr("Sessions")}</div>

  <div class="s-row">
    <div class="s-meta">
      <strong>{tr("Send control shortcuts to the session")}</strong>
      <span>{tr("While a terminal or a remote desktop has the focus, Ctrl+F, Ctrl+P, Ctrl+N and similar keys reach the session. Turn this off to let the shortcuts below act there too.")}</span>
    </div>
    <ToggleSwitch
      bind:checked={draft.ui_terminal_passthrough_ctrl}
      ariaLabel={tr("Send control shortcuts to the session")}
      onchange={oncommit}
    />
  </div>
</div>

<div class="s-card">
  <div class="s-card-header-bar">
    <div class="s-card-title">{tr("Keybindings")}</div>
    {#if hasAnyOverride}
      <button type="button" class="s-btn-subtle" onclick={() => void resetAll()}>
        {tr("Reset All")}
      </button>
    {/if}
  </div>

  {#if loading}
    <div class="s-empty">{tr("Loading keybindings…")}</div>
  {:else}
    <div class="kb-accordion-list">
      {#each store.keybindings as group (group.id)}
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
              <strong>{tr(group.label)}</strong>
              <span>{tr(group.subtitle)}</span>
            </span>
            <svg class="kb-chevron" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5">
              <path d="m4.5 6.5 3.5 3.5 3.5-3.5" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
          </button>

          {#if openGroupId === group.id}
            <div class="kb-items">
              {#each group.items as item (item.action)}
                <div class="kb-item">
                  <span class="kb-item-label">{tr(item.label)}</span>
                  <div class="kb-item-actions">
                    <button
                      type="button"
                      class={["kb-pill", recordingAction === item.action && "recording"]}
                      onclick={(e) => {
                        // A click does not focus a button in the web view of macOS.
                        e.currentTarget.focus();
                        recordingAction = recordingAction === item.action ? null : item.action;
                      }}
                      onblur={() => (recordingAction = null)}
                      onkeydown={(e) => void handleRecordKeydown(e, item.action)}
                    >
                      {recordingAction === item.action
                        ? tr("Press keys… (Esc)")
                        : formatAccel(item.current_accel, isMac) || tr("Not set")}
                    </button>
                    {#if item.is_overridden}
                      <button
                        type="button"
                        class="kb-reset"
                        title={tr("Reset to default")}
                        onclick={() => void resetBinding(item.action, item.default_accel)}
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
    border-top: 1px solid color-mix(in srgb, var(--text-primary) 4%, transparent);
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
