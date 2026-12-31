<script lang="ts">
  import { tr } from "../../lib/i18n.svelte";
  import { resolveFaClass } from "../../lib/iconClass";

  interface Props {
    value: string | null;
    /** Shown while no icon is chosen. */
    fallback: string;
    pickerOpen: boolean;
  }

  let { value = $bindable(), fallback, pickerOpen = $bindable() }: Props = $props();

  const preview = $derived.by(() => {
    const raw = value?.trim();
    if (!raw) return null;
    if (/[^\x20-\x7E]/.test(raw)) return { emoji: raw };
    const faClass = resolveFaClass(raw);
    return faClass ? { faClass } : null;
  });

  function closeOutside(e: MouseEvent): void {
    if (pickerOpen && e.target instanceof Element && !e.target.closest(".icon-field-anchor")) {
      pickerOpen = false;
    }
  }
</script>

<svelte:window onclick={closeOutside} />

<div class="icon-field-anchor">
  <div class={["icon-input-wrap", pickerOpen && "focused"]}>
    <span class="icon-preview-slot" aria-hidden="true">
      {#if preview?.emoji}
        <span class="ip-mini-emo">{preview.emoji}</span>
      {:else}
        <i class={[preview?.faClass ?? fallback, "ip-mini-fa"]}></i>
      {/if}
    </span>
    <input
      type="text"
      class="icon-bare-input"
      aria-label={tr("Icon")}
      placeholder={tr("Emoji or icon name")}
      value={value ?? ""}
      oninput={(e) => (value = e.currentTarget.value)}
    />
    {#if value}
      <button
        type="button"
        class="icon-clear-btn"
        title={tr("Clear icon")}
        aria-label={tr("Clear icon")}
        onclick={() => (value = null)}
      >
        ×
      </button>
    {/if}
  </div>
  <button
    type="button"
    class={["cm-ico-btn", pickerOpen && "active"]}
    title={tr("Choose icon")}
    aria-label={tr("Choose icon")}
    onclick={() => (pickerOpen = !pickerOpen)}
  >
    <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.4">
      <rect x="2.5" y="2.5" width="4.4" height="4.4" rx="0.9" />
      <rect x="9.1" y="2.5" width="4.4" height="4.4" rx="0.9" />
      <rect x="2.5" y="9.1" width="4.4" height="4.4" rx="0.9" />
      <rect x="9.1" y="9.1" width="4.4" height="4.4" rx="0.9" />
    </svg>
  </button>

  {#if pickerOpen}
    {#await import("./IconPicker.svelte") then { default: IconPicker }}
      <IconPicker
        selected={value ?? ""}
        onselect={(val) => (value = val)}
        onclose={() => (pickerOpen = false)}
      />
    {/await}
  {/if}
</div>

<style>
  .icon-field-anchor {
    position: relative;
    display: flex;
    align-items: center;
    gap: 6px;
    width: 320px;
    flex-shrink: 0;
  }

  .icon-input-wrap {
    flex: 1;
    min-width: 0;
    height: 30px;
    padding: 0 8px;
    border-radius: 6px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    display: flex;
    align-items: center;
    gap: 7px;
  }

  .icon-input-wrap:focus-within,
  .icon-input-wrap.focused {
    border-color: var(--accent-blue);
  }

  .icon-preview-slot {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    flex-shrink: 0;
    width: 16px;
  }

  .ip-mini-emo,
  .ip-mini-fa {
    font-size: 13px;
    line-height: 1;
  }

  .icon-bare-input {
    flex: 1;
    min-width: 0;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-size: 12.5px;
  }

  .icon-clear-btn {
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: color-mix(in srgb, var(--text-primary) 14%, transparent);
    color: var(--bg-app);
    font-size: 12px;
    font-weight: 700;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .icon-clear-btn:hover {
    background: color-mix(in srgb, var(--text-primary) 28%, transparent);
  }

  .cm-ico-btn {
    width: 30px;
    height: 30px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .cm-ico-btn:hover,
  .cm-ico-btn.active {
    color: var(--text-primary);
    background: var(--bg-active-row);
    border-color: var(--accent-blue);
  }
</style>
