<script lang="ts">
  interface Props {
    value: number;
    min: number;
    max: number;
    step?: number;
    formatThousands?: boolean;
    disabled?: boolean;
    onchange?: (value: number) => void;
  }

  let {
    value = $bindable(0),
    min,
    max,
    step = 1,
    formatThousands = false,
    disabled = false,
    onchange,
  }: Props = $props();

  const displayValue = $derived(formatThousands ? value.toLocaleString("en-US") : String(value));

  function update(next: number): void {
    if (disabled) return;
    const clamped = Math.max(min, Math.min(max, next));
    if (clamped !== value) {
      value = clamped;
      onchange?.(clamped);
    }
  }
</script>

<div class={["stepper", disabled && "disabled"]}>
  <button
    type="button"
    class="step-btn"
    aria-label="Decrease"
    disabled={disabled || value <= min}
    onclick={() => update(value - step)}
  >
    −
  </button>
  <span class="step-val">{displayValue}</span>
  <button
    type="button"
    class="step-btn"
    aria-label="Increase"
    disabled={disabled || value >= max}
    onclick={() => update(value + step)}
  >
    +
  </button>
</div>

<style>
  .stepper {
    display: inline-flex;
    align-items: center;
    height: 28px;
    border-radius: 6px;
    background: var(--bg-app);
    border: 1px solid var(--border-strong);
    overflow: hidden;
    flex-shrink: 0;
  }

  .stepper.disabled {
    opacity: 0.45;
  }

  .step-btn {
    width: 26px;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    font-size: 14px;
    line-height: 1;
    transition: background-color 120ms ease, color 120ms ease;
  }

  .step-btn:hover:not(:disabled) {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .step-btn:disabled {
    opacity: 0.35;
    cursor: not-allowed;
  }

  .step-val {
    min-width: 44px;
    padding: 0 8px;
    text-align: center;
    font-size: 12.5px;
    font-variant-numeric: tabular-nums;
    color: var(--text-primary);
    border-left: 1px solid var(--border-subtle);
    border-right: 1px solid var(--border-subtle);
    line-height: 26px;
  }
</style>
