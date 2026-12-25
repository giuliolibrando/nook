<script lang="ts">
  import { tr } from "../../lib/i18n.svelte";
  import { onDestroy, untrack } from "svelte";

  interface Props {
    value: number;
    min: number;
    max: number;
    step?: number;
    formatThousands?: boolean;
    disabled?: boolean;
    ariaLabel?: string;
    onchange?: (value: number) => void;
  }

  let {
    value = $bindable(0),
    min,
    max,
    step = 1,
    formatThousands = false,
    disabled = false,
    ariaLabel = tr("Numeric value"),
    onchange,
  }: Props = $props();

  let editing = $state(false);
  let draftText = $state("");
  let errorMsg = $state<string | null>(null);
  let inputEl = $state<HTMLInputElement | null>(null);
  /** The value before the user typed: what is left of a number that is not accepted. */
  let valueBefore = 0;
  let holdTimeout: ReturnType<typeof setTimeout> | null = null;
  let holdInterval: ReturnType<typeof setInterval> | null = null;

  const formattedValue = $derived(
    formatThousands ? value.toLocaleString("en-US") : String(value),
  );

  $effect(() => {
    const external = value;
    untrack(() => {
      if (!editing) {
        draftText = formatThousands ? external.toLocaleString("en-US") : String(external);
        errorMsg = null;
      }
    });
  });

  // A form with a number that is not accepted must not be saved without it.
  $effect(() => inputEl?.setCustomValidity(errorMsg ?? ""));

  function restore(): void {
    if (value === valueBefore) return;
    value = valueBefore;
    onchange?.(valueBefore);
  }

  function update(next: number): void {
    if (disabled) return;
    const clamped = Math.max(min, Math.min(max, next));
    errorMsg = null;
    if (clamped !== value) {
      value = clamped;
      onchange?.(clamped);
    }
    draftText = formatThousands ? clamped.toLocaleString("en-US") : String(clamped);
  }

  function parseCandidate(raw: string): number | null {
    const cleaned = raw.replace(/,/g, "").trim();
    if (!cleaned || !/^-?\d+$/.test(cleaned)) return null;
    const num = Number.parseInt(cleaned, 10);
    return Number.isFinite(num) ? num : null;
  }

  function handleInput(raw: string): void {
    draftText = raw;
    const parsed = parseCandidate(raw);
    if (parsed === null) {
      errorMsg = raw.trim() === "" ? null : tr("Enter a number ({min}–{max})", { min, max });
      restore();
      return;
    }
    if (parsed < min || parsed > max) {
      errorMsg = tr("Value must be between {min} and {max}", { min, max });
      restore();
      return;
    }
    errorMsg = null;
    if (parsed !== value) {
      value = parsed;
      onchange?.(parsed);
    }
  }

  function commitDraft(): void {
    editing = false;
    const parsed = parseCandidate(draftText);
    if (parsed === null) {
      errorMsg = tr("Enter a number ({min}–{max})", { min, max });
      return;
    }
    if (parsed < min || parsed > max) {
      errorMsg = tr("Value must be between {min} and {max}", { min, max });
      return;
    }
    errorMsg = null;
    if (parsed !== value) {
      value = parsed;
      onchange?.(parsed);
    }
    draftText = formatThousands ? parsed.toLocaleString("en-US") : String(parsed);
  }

  function handleKeydown(e: KeyboardEvent): void {
    if (e.key === "Enter") {
      e.preventDefault();
      commitDraft();
    } else if (e.key === "Escape") {
      editing = false;
      errorMsg = null;
      draftText = formattedValue;
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      update(value + step);
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      update(value - step);
    }
  }

  function stopHold(): void {
    if (holdTimeout) {
      clearTimeout(holdTimeout);
      holdTimeout = null;
    }
    if (holdInterval) {
      clearInterval(holdInterval);
      holdInterval = null;
    }
  }

  function startHold(delta: number): void {
    if (disabled) return;
    stopHold();
    holdTimeout = setTimeout(() => {
      holdInterval = setInterval(() => {
        update(value + delta);
      }, 60);
    }, 350);
  }

  onDestroy(() => {
    stopHold();
  });
</script>

<div class="stepper-wrap">
  <div class={["stepper", disabled && "disabled", errorMsg && "invalid"]}>
    <button
      type="button"
      class="step-btn"
      aria-label={tr("Decrease")}
      disabled={disabled || value <= min}
      onclick={() => update(value - step)}
      onpointerdown={() => startHold(-step)}
      onpointerup={stopHold}
      onpointerleave={stopHold}
      onpointercancel={stopHold}
    >
      −
    </button>
    <input
      type="text"
      inputmode="numeric"
      class="step-input"
      aria-label={ariaLabel}
      aria-invalid={errorMsg ? "true" : undefined}
      {disabled}
      bind:this={inputEl}
      value={editing || errorMsg ? draftText : formattedValue}
      onfocus={(e) => {
        editing = true;
        if (!errorMsg) {
          valueBefore = value;
          draftText = String(value);
        }
        (e.currentTarget as HTMLInputElement).select();
      }}
      oninput={(e) => handleInput((e.currentTarget as HTMLInputElement).value)}
      onblur={commitDraft}
      onkeydown={handleKeydown}
    />
    <button
      type="button"
      class="step-btn"
      aria-label={tr("Increase")}
      disabled={disabled || value >= max}
      onclick={() => update(value + step)}
      onpointerdown={() => startHold(step)}
      onpointerup={stopHold}
      onpointerleave={stopHold}
      onpointercancel={stopHold}
    >
      +
    </button>
  </div>
  {#if errorMsg}
    <span class="step-err" role="alert">{errorMsg}</span>
  {/if}
</div>

<style>
  .stepper-wrap {
    display: inline-flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 3px;
    flex-shrink: 0;
  }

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

  .stepper:focus-within {
    border-color: var(--accent-blue);
  }

  .stepper.invalid {
    border-color: var(--status-red);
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

  .step-input {
    width: 66px;
    height: 100%;
    padding: 0 6px;
    text-align: center;
    font-size: 12.5px;
    font-variant-numeric: tabular-nums;
    color: var(--text-primary);
    background: transparent;
    border: none;
    border-left: 1px solid var(--border-subtle);
    border-right: 1px solid var(--border-subtle);
    outline: none;
  }

  .step-err {
    font-size: 11px;
    color: var(--status-red);
    line-height: 1.2;
  }
</style>
