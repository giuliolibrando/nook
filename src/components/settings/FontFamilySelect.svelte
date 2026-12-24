<script lang="ts">
  import { tr } from "../../lib/i18n.svelte";
  interface Props {
    value: string;
    options: string[];
    onchange?: (font: string) => void;
  }

  let { value = $bindable("Monospace"), options, onchange }: Props = $props();

  let open = $state(false);
  let rootEl = $state<HTMLDivElement | null>(null);

  function fontCss(name: string): string {
    if (name.toLowerCase() === "monospace") return "monospace";
    return `"${name.replace(/"/g, "")}", monospace`;
  }

  function selectFont(font: string): void {
    open = false;
    if (value !== font) {
      value = font;
      onchange?.(font);
    }
  }

  function handleWindowPointerDown(e: PointerEvent): void {
    if (!open || !rootEl) return;
    if (!rootEl.contains(e.target as Node)) {
      open = false;
    }
  }
</script>

<svelte:window onpointerdown={handleWindowPointerDown} />

<div class="font-select" bind:this={rootEl}>
  <button
    type="button"
    class={["fs-trigger", open && "open"]}
    aria-haspopup="listbox"
    aria-expanded={open}
    onclick={() => (open = !open)}
    onkeydown={(e) => {
      if (e.key === "Escape") open = false;
    }}
  >
    <span class="fs-value" style={`font-family: ${fontCss(value)};`}>{value}</span>
    <svg
      class="fs-chev"
      viewBox="0 0 16 16"
      width="12"
      height="12"
      fill="none"
      stroke="currentColor"
      stroke-width="1.6"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      <path d="M5 6.2 8 3.2 11 6.2" />
      <path d="M5 9.8 8 12.8 11 9.8" />
    </svg>
  </button>

  {#if open}
    <div
      class="fs-menu"
      role="listbox"
      aria-label={tr("Font family")}
      tabindex="-1"
      onkeydown={(e) => {
        if (e.key === "Escape") open = false;
      }}
    >
      {#each options as font (font)}
        <button
          type="button"
          role="option"
          aria-selected={value === font}
          class={["fs-opt", value === font && "active"]}
          onclick={() => selectFont(font)}
        >
          <span class="fs-check" aria-hidden="true">
            {#if value === font}
              <svg viewBox="0 0 12 12" width="11" height="11" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="M2.2 6.3 4.7 8.8 9.8 3.4" />
              </svg>
            {/if}
          </span>
          <span class="fs-label" style={`font-family: ${fontCss(font)};`}>{font}</span>
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .font-select {
    position: relative;
    display: inline-flex;
  }

  .fs-trigger {
    min-width: 176px;
    height: 30px;
    padding: 0 10px 0 11px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-app);
    color: var(--text-primary);
    font-size: 12.5px;
    display: inline-flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    cursor: pointer;
    transition: border-color 120ms ease, background-color 120ms ease;
  }

  .fs-trigger:hover {
    border-color: var(--border-strong);
  }

  .fs-trigger.open {
    border-color: var(--accent-blue);
  }

  .fs-value {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .fs-chev {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .fs-menu {
    position: absolute;
    top: calc(100% + 6px);
    right: 0;
    z-index: 95;
    min-width: 210px;
    max-height: 260px;
    overflow-y: auto;
    padding: 5px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid color-mix(in srgb, var(--text-primary) 14%, transparent);
    box-shadow: 0 16px 38px rgba(0, 0, 0, 0.62);
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .fs-opt {
    width: 100%;
    padding: 6px 9px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 13px;
    display: flex;
    align-items: center;
    gap: 7px;
    text-align: left;
    cursor: pointer;
    transition: background-color 90ms ease, color 90ms ease;
  }

  .fs-opt:hover {
    background: var(--accent-blue);
    color: #ffffff;
  }

  .fs-opt.active {
    background: color-mix(in srgb, var(--accent-blue) 22%, transparent);
    color: var(--text-primary);
  }

  .fs-opt.active:hover {
    background: var(--accent-blue);
  }

  .fs-check {
    width: 13px;
    height: 13px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .fs-label {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
