<script lang="ts">
  interface SegmentOption {
    value: string;
    label: string;
  }

  interface Props {
    value: string;
    options: SegmentOption[];
    onchange?: (value: string) => void;
  }

  let { value = $bindable(""), options, onchange }: Props = $props();

  function pick(v: string): void {
    if (v === value) return;
    value = v;
    onchange?.(v);
  }
</script>

<div class="segmented" role="radiogroup">
  {#each options as opt (opt.value)}
    <button
      type="button"
      role="radio"
      aria-checked={value.toLowerCase() === opt.value.toLowerCase()}
      class={["seg-btn", value.toLowerCase() === opt.value.toLowerCase() && "active"]}
      onclick={() => pick(opt.value)}
    >
      {opt.label}
    </button>
  {/each}
</div>

<style>
  .segmented {
    display: inline-flex;
    align-items: center;
    padding: 2px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    gap: 2px;
    flex-shrink: 0;
  }

  .seg-btn {
    height: 24px;
    padding: 0 11px;
    border-radius: 5px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
    transition: background-color 130ms ease, color 130ms ease;
    white-space: nowrap;
  }

  .seg-btn:hover:not(.active) {
    color: var(--text-primary);
    background: var(--bg-hover);
  }

  .seg-btn.active {
    background: var(--accent-blue);
    color: #ffffff;
  }
</style>
