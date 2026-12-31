<script lang="ts">
  interface Props {
    checked: boolean;
    disabled?: boolean;
    ariaLabel?: string;
    onchange?: (checked: boolean) => void;
  }

  let { checked = $bindable(false), disabled = false, ariaLabel = "", onchange }: Props = $props();

  function toggle(): void {
    if (disabled) return;
    // Who shows it may not take the new value at once, as when it asks first.
    const next = !checked;
    checked = next;
    onchange?.(next);
  }
</script>

<button
  type="button"
  role="switch"
  aria-checked={checked}
  aria-label={ariaLabel || undefined}
  {disabled}
  class={["toggle-switch", checked && "on", disabled && "disabled"]}
  onclick={toggle}
>
  <span class="knob"></span>
</button>

<style>
  .toggle-switch {
    position: relative;
    width: 36px;
    height: 20px;
    border-radius: 999px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    padding: 0;
    flex-shrink: 0;
    transition: background-color 140ms ease, border-color 140ms ease;
    cursor: pointer;
  }

  .toggle-switch:hover:not(.disabled) {
    border-color: color-mix(in srgb, var(--text-primary) 25%, transparent);
  }

  .toggle-switch.on {
    background: var(--accent-blue);
    border-color: var(--accent-blue);
  }

  .toggle-switch.disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .knob {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: #ffffff;
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.35);
    transition: transform 140ms cubic-bezier(0.22, 1, 0.36, 1);
  }

  .toggle-switch.on .knob {
    transform: translateX(16px);
  }
</style>
