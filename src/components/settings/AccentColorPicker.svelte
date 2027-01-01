<script lang="ts">
  import { tr } from "../../lib/i18n.svelte";
  interface Props {
    value: string;
    onchange?: (hex: string) => void;
    /** What the color is of, when it is not the accent. Then there is one button, without the presets. */
    label?: string;
    /** Goes back to the default color, when this is another one. */
    onreset?: () => void;
    /** Shows the single button as a wheel, next to the swatches that the parent has; `picked` when the color is none of those. */
    wheel?: { picked: boolean };
  }

  let { value = $bindable("#2f6df6"), onchange, label, onreset, wheel }: Props = $props();

  const PRESETS = [
    { hex: "#2f6df6", get name() { return tr("Blue"); } },
    { hex: "#9b59d6", get name() { return tr("Purple"); } },
    { hex: "#e64980", get name() { return tr("Pink"); } },
    { hex: "#ef4444", get name() { return tr("Red"); } },
    { hex: "#f97316", get name() { return tr("Orange"); } },
    { hex: "#f5b942", get name() { return tr("Amber"); } },
    { hex: "#22c55e", get name() { return tr("Green"); } },
  ] as const;

  const DEFAULT_PALETTE = [
    "#ef4444",
    "#f97316",
    "#f5b942",
    "#22c55e",
    "#10b981",
    "#2f6df6",
    "#9b59d6",
    "#e64980",
    "#38bdf8",
    "#6366f1",
    "#7b2cbf",
    "#a16207",
    "#9a5b4e",
    "#9ca3af",
    "#ffffff",
    "#18181b",
  ];

  const CUSTOM_COLOR_STORAGE_KEY = "nook.customAccentColor.v1";

  function loadCustomColor(): string | null {
    try {
      const raw = window.localStorage.getItem(CUSTOM_COLOR_STORAGE_KEY);
      if (raw && /^#[0-9a-fA-F]{6}$/.test(raw)) return raw.toLowerCase();
    } catch {
      // Ignore storage access issues.
    }
    return null;
  }

  function saveCustomColor(hex: string): void {
    customColor = hex.toLowerCase();
    try {
      window.localStorage.setItem(CUSTOM_COLOR_STORAGE_KEY, customColor);
    } catch {
      // Ignore storage failures.
    }
  }

  function clamp(n: number, min: number, max: number): number {
    return Math.max(min, Math.min(max, n));
  }

  function hexToRgb(hex: string): [number, number, number] {
    const clean = /^#[0-9a-fA-F]{6}$/.test(hex) ? hex : "#2f6df6";
    return [
      parseInt(clean.slice(1, 3), 16),
      parseInt(clean.slice(3, 5), 16),
      parseInt(clean.slice(5, 7), 16),
    ];
  }

  function rgbToHex(r: number, g: number, b: number): string {
    return (
      "#" +
      [clamp(Math.round(r), 0, 255), clamp(Math.round(g), 0, 255), clamp(Math.round(b), 0, 255)]
        .map((c) => c.toString(16).padStart(2, "0"))
        .join("")
    );
  }

  function rgbToHsv(r: number, g: number, b: number): [number, number, number] {
    const rn = r / 255;
    const gn = g / 255;
    const bn = b / 255;
    const max = Math.max(rn, gn, bn);
    const min = Math.min(rn, gn, bn);
    const d = max - min;
    let h = 0;
    if (d !== 0) {
      if (max === rn) h = ((gn - bn) / d) % 6;
      else if (max === gn) h = (bn - rn) / d + 2;
      else h = (rn - gn) / d + 4;
      h = Math.round(h * 60);
      if (h < 0) h += 360;
    }
    const s = max === 0 ? 0 : d / max;
    return [h, s, max];
  }

  function hsvToRgb(h: number, s: number, v: number): [number, number, number] {
    const c = v * s;
    const x = c * (1 - Math.abs(((h / 60) % 2) - 1));
    const m = v - c;
    let r = 0;
    let g = 0;
    let b = 0;
    if (h < 60) [r, g, b] = [c, x, 0];
    else if (h < 120) [r, g, b] = [x, c, 0];
    else if (h < 180) [r, g, b] = [0, c, x];
    else if (h < 240) [r, g, b] = [0, x, c];
    else if (h < 300) [r, g, b] = [x, 0, c];
    else [r, g, b] = [c, 0, x];
    return [Math.round((r + m) * 255), Math.round((g + m) * 255), Math.round((b + m) * 255)];
  }

  let open = $state(false);
  let hue = $state(221);
  let sat = $state(0.81);
  let val = $state(0.96);
  let hexInput = $state("#2F6DF6");
  let rgbR = $state(47);
  let rgbG = $state(109);
  let rgbB = $state(246);
  let customColor = $state<string | null>(loadCustomColor());
  let rootEl = $state<HTMLDivElement | null>(null);
  let svBoxEl = $state<HTMLDivElement | null>(null);
  let hueBarEl = $state<HTMLDivElement | null>(null);
  let hexInputEl = $state<HTMLInputElement | null>(null);

  const normalizedValue = $derived(
    /^#[0-9a-fA-F]{6}$/.test(value) ? value.toLowerCase() : "#2f6df6",
  );
  const isPresetColor = (hex: string): boolean =>
    PRESETS.some((p) => p.hex.toLowerCase() === hex.toLowerCase());
  const effectiveCustomColor = $derived(
    customColor ?? (!isPresetColor(normalizedValue) ? normalizedValue : null),
  );

  function syncFromHex(hex: string): void {
    const [r, g, b] = hexToRgb(hex);
    const [h, s, v] = rgbToHsv(r, g, b);
    rgbR = r;
    rgbG = g;
    rgbB = b;
    hue = h;
    sat = s;
    val = v;
    hexInput = rgbToHex(r, g, b).toUpperCase();
  }

  $effect(() => {
    syncFromHex(normalizedValue);
  });

  function applyColor(hex: string, commit = true, fromPicker = false): void {
    const clean = hex.toLowerCase();
    value = clean;
    if (fromPicker && !label && !isPresetColor(clean)) {
      saveCustomColor(clean);
    }
    if (commit) onchange?.(clean);
  }

  function applyHsv(nextH: number, nextS: number, nextV: number, commit = false): void {
    hue = clamp(nextH, 0, 360);
    sat = clamp(nextS, 0, 1);
    val = clamp(nextV, 0, 1);
    const [r, g, b] = hsvToRgb(hue, sat, val);
    rgbR = r;
    rgbG = g;
    rgbB = b;
    const hex = rgbToHex(r, g, b);
    hexInput = hex.toUpperCase();
    applyColor(hex, commit, true);
  }

  function startSvDrag(e: PointerEvent): void {
    if (!svBoxEl) return;
    e.preventDefault();
    const box = svBoxEl;
    const update = (ev: PointerEvent, commit: boolean) => {
      const rect = box.getBoundingClientRect();
      const s = clamp((ev.clientX - rect.left) / rect.width, 0, 1);
      const v = clamp(1 - (ev.clientY - rect.top) / rect.height, 0, 1);
      applyHsv(hue, s, v, commit);
    };
    update(e, false);
    const onMove = (ev: PointerEvent) => update(ev, false);
    const onUp = (ev: PointerEvent) => {
      update(ev, true);
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  }

  function startHueDrag(e: PointerEvent): void {
    if (!hueBarEl) return;
    e.preventDefault();
    const bar = hueBarEl;
    const update = (ev: PointerEvent, commit: boolean) => {
      const rect = bar.getBoundingClientRect();
      const h = clamp(((ev.clientX - rect.left) / rect.width) * 360, 0, 359.9);
      applyHsv(h, sat, val, commit);
    };
    update(e, false);
    const onMove = (ev: PointerEvent) => update(ev, false);
    const onUp = (ev: PointerEvent) => {
      update(ev, true);
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  }

  function commitHexInput(): void {
    const trimmed = hexInput.trim();
    const withHash = trimmed.startsWith("#") ? trimmed : `#${trimmed}`;
    if (/^#[0-9a-fA-F]{6}$/.test(withHash)) {
      syncFromHex(withHash);
      applyColor(withHash, true, true);
    } else {
      hexInput = normalizedValue.toUpperCase();
    }
  }

  function commitRgbInputs(): void {
    const hex = rgbToHex(Number(rgbR) || 0, Number(rgbG) || 0, Number(rgbB) || 0);
    syncFromHex(hex);
    applyColor(hex, true, true);
  }

  function saveCurrentCustomSwatch(): void {
    const cur = normalizedValue;
    saveCustomColor(cur);
    applyColor(cur, true, false);
    open = false;
  }

  async function pickWithEyedropper(): Promise<void> {
    const win = window as unknown as {
      EyeDropper?: new () => { open: () => Promise<{ sRGBHex: string }> };
    };
    if (win.EyeDropper) {
      try {
        const res = await new win.EyeDropper().open();
        if (/^#[0-9a-fA-F]{6}$/.test(res.sRGBHex)) {
          syncFromHex(res.sRGBHex);
          applyColor(res.sRGBHex, true, true);
          return;
        }
      } catch {
        // User cancelled EyeDropper.
      }
    }
    hexInputEl?.focus();
    hexInputEl?.select();
  }

  /** Puts the colors of a single button over the page, since the card around it cuts what goes beyond it. */
  function placeOver(node: HTMLElement): void {
    if (!label || !rootEl) return;
    const button = rootEl.getBoundingClientRect();
    const { width, height } = node.getBoundingClientRect();
    const below = button.bottom + 6;
    const top = below + height > window.innerHeight - 8 ? button.top - height - 6 : below;
    node.style.position = "fixed";
    node.style.right = "auto";
    node.style.left = `${Math.max(8, button.right - width)}px`;
    node.style.top = `${Math.max(8, Math.min(top, window.innerHeight - height - 8))}px`;
  }

  function handleWindowPointerDown(e: PointerEvent): void {
    if (!open || !rootEl) return;
    if (!rootEl.contains(e.target as Node)) {
      open = false;
    }
  }
</script>

<svelte:window
  onkeydowncapture={(e) => {
    if (!open || e.key !== "Escape") return;
    // For the colors only, and not for the dialog they are in.
    e.preventDefault();
    open = false;
  }}
  onpointerdown={handleWindowPointerDown}
  onresize={() => label && (open = false)}
  onscrollcapture={() => label && (open = false)}
/>

<div class="accent-picker" bind:this={rootEl}>
  {#if label && wheel}
    <button
      type="button"
      class={["square-wheel", wheel.picked && "picked"]}
      aria-label={label}
      title={label}
      aria-expanded={open}
      onclick={() => (open = !open)}
    >
      {#if wheel.picked}<span style:background={normalizedValue}></span>{/if}
    </button>
  {:else if label}
    <button type="button" class="one-btn" aria-label={label} title={label} aria-expanded={open} onclick={() => (open = !open)}>
      <span class="one-color" style:background={normalizedValue}></span>
      <svg viewBox="0 0 12 12" width="10" height="10" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="m2.5 4.3 3.5 3.5 3.5-3.5" />
      </svg>
    </button>
  {:else}
    <div class="swatch-row" role="radiogroup" aria-label={tr("Accent color")}>
      {#each PRESETS as preset (preset.hex)}
        <button
          type="button"
          role="radio"
          aria-checked={normalizedValue === preset.hex}
          aria-label={preset.name}
          title={preset.name}
          class={["swatch-dot", normalizedValue === preset.hex && "selected"]}
          style={`background: ${preset.hex};`}
          onclick={() => {
            applyColor(preset.hex, true);
            open = false;
          }}
        >
          {#if normalizedValue === preset.hex}
            <svg viewBox="0 0 12 12" width="11" height="11" fill="none" stroke="#ffffff" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M2.5 6.3 4.8 8.6 9.5 3.6" />
            </svg>
          {/if}
        </button>
      {/each}

      {#if effectiveCustomColor}
        <button
          type="button"
          role="radio"
          aria-checked={normalizedValue === effectiveCustomColor}
          aria-label={tr("Custom {effectiveCustomColor}", { effectiveCustomColor: effectiveCustomColor.toUpperCase() })}
          title={tr("Custom ({effectiveCustomColor})", { effectiveCustomColor: effectiveCustomColor.toUpperCase() })}
          class={["swatch-dot", normalizedValue === effectiveCustomColor && "selected"]}
          style={`background: ${effectiveCustomColor};`}
          onclick={() => {
            applyColor(effectiveCustomColor, true, false);
            open = false;
          }}
        >
          {#if normalizedValue === effectiveCustomColor}
            <svg viewBox="0 0 12 12" width="11" height="11" fill="none" stroke="#ffffff" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M2.5 6.3 4.8 8.6 9.5 3.6" />
            </svg>
          {/if}
        </button>
      {/if}

      <button
        type="button"
        class={["swatch-dot wheel-btn", open && "selected"]}
        aria-label={tr("Custom accent color")}
        aria-expanded={open}
        title={tr("Custom color picker")}
        onclick={() => (open = !open)}
      >
        <span class="wheel-inner"></span>
      </button>
    </div>
  {/if}

  {#if open}
    <div
      class="cp-popover"
      {@attach placeOver}
      role="dialog"
      aria-label={label ?? tr("Custom accent color picker")}
      tabindex="-1"
      onkeydown={(e) => {
        // Enter confirms the number, and not the form around the colors.
        if (e.key !== "Enter" || !(e.target instanceof HTMLInputElement)) return;
        e.preventDefault();
        e.target.blur();
      }}
    >
      <div
        class="cp-sv"
        role="slider"
        aria-label={tr("Color saturation and brightness")}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(sat * 100)}
        tabindex="0"
        bind:this={svBoxEl}
        style={`background-color: hsl(${hue}, 100%, 50%);`}
        onpointerdown={startSvDrag}
      >
        <div class="cp-sv-white"></div>
        <div class="cp-sv-black"></div>
        <div
          class="cp-sv-thumb"
          style={`left: ${sat * 100}%; top: ${(1 - val) * 100}%;`}
        ></div>
      </div>

      <div
        class="cp-hue"
        role="slider"
        aria-label={tr("Color hue")}
        aria-valuemin={0}
        aria-valuemax={360}
        aria-valuenow={Math.round(hue)}
        tabindex="0"
        bind:this={hueBarEl}
        onpointerdown={startHueDrag}
      >
        <div class="cp-hue-thumb" style={`left: ${(hue / 360) * 100}%;`}></div>
      </div>

      <div class="cp-hex-row">
        <button
          type="button"
          class="cp-icon-btn"
          title={tr("Pick color")}
          aria-label={tr("Pick color")}
          onclick={() => void pickWithEyedropper()}
        >
          <i class="fa-solid fa-eye-dropper" aria-hidden="true"></i>
        </button>
        <div class="cp-hex-wrap">
          <input
            bind:this={hexInputEl}
            type="text"
            class="cp-hex-input"
            aria-label={tr("Hex color")}
            bind:value={hexInput}
            maxlength="7"
            spellcheck="false"
            onchange={commitHexInput}
            onkeydown={(e) => {
              if (e.key === "Enter") commitHexInput();
            }}
          />
          <span class="cp-hex-preview" style={`background: ${normalizedValue};`}></span>
        </div>
        {#if !label}
          <button
            type="button"
            class="cp-icon-btn"
            title={tr("Save as custom accent color")}
            aria-label={tr("Save as custom accent color")}
            onclick={saveCurrentCustomSwatch}
          >
            +
          </button>
        {/if}
      </div>

      <div class="cp-rgb-row">
        <label class="cp-rgb-field">
          <span>R</span>
          <input
            type="number"
            min="0"
            max="255"
            bind:value={rgbR}
            onchange={commitRgbInputs}
          />
        </label>
        <label class="cp-rgb-field">
          <span>G</span>
          <input
            type="number"
            min="0"
            max="255"
            bind:value={rgbG}
            onchange={commitRgbInputs}
          />
        </label>
        <label class="cp-rgb-field">
          <span>B</span>
          <input
            type="number"
            min="0"
            max="255"
            bind:value={rgbB}
            onchange={commitRgbInputs}
          />
        </label>
      </div>

      <div class="cp-palette">
        {#each DEFAULT_PALETTE as swatch, idx (`${swatch}-${idx}`)}
          <button
            type="button"
            class={["cp-mini-swatch", normalizedValue === swatch.toLowerCase() && "active"]}
            style={`background: ${swatch};`}
            title={swatch.toUpperCase()}
            aria-label={tr("Select {swatch}", { swatch })}
            onclick={() => {
              syncFromHex(swatch);
              applyColor(swatch, true, true);
            }}
          ></button>
        {/each}
      </div>

      {#if onreset}
        <button
          type="button"
          class="cp-reset"
          onclick={() => {
            open = false;
            onreset();
          }}
        >
          {tr("Use the default color")}
        </button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .accent-picker {
    position: relative;
    display: inline-flex;
    align-items: center;
  }

  .swatch-row {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }

  .swatch-dot {
    width: 24px;
    height: 24px;
    border-radius: 50%;
    border: 2px solid transparent;
    padding: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: transform 110ms ease, box-shadow 120ms ease;
    flex-shrink: 0;
  }

  .swatch-dot:hover {
    transform: scale(1.08);
  }

  .swatch-dot.selected {
    box-shadow: 0 0 0 2px var(--bg-card), 0 0 0 3.5px var(--text-secondary);
  }

  .one-btn {
    height: 26px;
    padding: 0 7px 0 4px;
    border-radius: 6px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-secondary);
  }

  .one-btn:hover {
    background: var(--bg-active-row);
  }

  .one-color {
    width: 22px;
    height: 16px;
    border-radius: 3px;
  }

  .cp-reset {
    height: 26px;
    border-radius: 6px;
    border: 1px solid var(--border-strong);
    background: var(--bg-app);
    color: var(--text-secondary);
    font-size: 11.5px;
  }

  .cp-reset:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .wheel-btn {
    background: conic-gradient(
      from 0deg,
      #ff3b30,
      #ff9500,
      #ffcc00,
      #34c759,
      #00c7be,
      #007aff,
      #5856d6,
      #af52de,
      #ff2d55,
      #ff3b30
    );
    padding: 2px;
  }

  .square-wheel {
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    padding: 0;
    border: 0;
    border-radius: 5px;
    background: conic-gradient(#ff3b30, #ffcc00, #34c759, #00c7be, #007aff, #af52de, #ff2d55, #ff3b30);
  }

  .square-wheel.picked {
    box-shadow: 0 0 0 2px var(--bg-surface), 0 0 0 4px var(--text-secondary);
  }

  .square-wheel span {
    width: 12px;
    height: 12px;
    border-radius: 3px;
    border: 1.5px solid #ffffff;
  }

  .wheel-inner {
    width: 100%;
    height: 100%;
    border-radius: 50%;
    background: radial-gradient(circle, rgba(255, 255, 255, 0.35) 0%, rgba(255, 255, 255, 0) 65%);
  }

  .cp-popover {
    position: absolute;
    top: calc(100% + 10px);
    right: 0;
    z-index: 90;
    width: 224px;
    padding: 10px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow: 0 18px 44px rgba(0, 0, 0, 0.35);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .cp-sv {
    position: relative;
    width: 100%;
    height: 128px;
    border-radius: 8px;
    overflow: hidden;
    cursor: crosshair;
    touch-action: none;
  }

  .cp-sv-white {
    position: absolute;
    inset: 0;
    background: linear-gradient(to right, #ffffff, rgba(255, 255, 255, 0));
  }

  .cp-sv-black {
    position: absolute;
    inset: 0;
    background: linear-gradient(to top, #000000, rgba(0, 0, 0, 0));
  }

  .cp-sv-thumb {
    position: absolute;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    border: 2px solid #ffffff;
    box-shadow: 0 0 0 1px rgba(0, 0, 0, 0.55), 0 2px 5px rgba(0, 0, 0, 0.45);
    transform: translate(-50%, -50%);
    pointer-events: none;
  }

  .cp-hue {
    position: relative;
    width: 100%;
    height: 11px;
    border-radius: 999px;
    background: linear-gradient(
      to right,
      #ff0000 0%,
      #ffff00 17%,
      #00ff00 33%,
      #00ffff 50%,
      #0000ff 67%,
      #ff00ff 83%,
      #ff0000 100%
    );
    cursor: pointer;
    touch-action: none;
  }

  .cp-hue-thumb {
    position: absolute;
    top: 50%;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: #ffffff;
    border: 2px solid #1b1c22;
    box-shadow: 0 0 0 1px rgba(255, 255, 255, 0.65);
    transform: translate(-50%, -50%);
    pointer-events: none;
  }

  .cp-hex-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .cp-icon-btn {
    width: 28px;
    height: 28px;
    border-radius: 6px;
    border: 1px solid var(--border-strong);
    background: var(--bg-app);
    color: var(--text-secondary);
    font-size: 13px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
  }

  .cp-icon-btn:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .cp-hex-wrap {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    padding: 0 6px 0 8px;
    border-radius: 6px;
    border: 1px solid var(--border-strong);
    background: var(--bg-app);
    min-width: 0;
  }

  .cp-hex-input {
    width: 100%;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-size: 11.5px;
    outline: none;
    user-select: text;
    -webkit-user-select: text;
  }

  .cp-hex-preview {
    width: 16px;
    height: 16px;
    border-radius: 4px;
    border: 1px solid color-mix(in srgb, var(--text-primary) 20%, transparent);
    flex-shrink: 0;
  }

  .cp-rgb-row {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 6px;
  }

  .cp-rgb-field {
    display: flex;
    align-items: center;
    gap: 4px;
    height: 26px;
    padding: 0 6px;
    border-radius: 6px;
    border: 1px solid var(--border-strong);
    background: var(--bg-app);
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .cp-rgb-field input {
    width: 100%;
    min-width: 0;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 11.5px;
    font-family: var(--font-mono);
    outline: none;
    -moz-appearance: textfield;
    appearance: textfield;
    user-select: text;
    -webkit-user-select: text;
  }

  .cp-rgb-field input::-webkit-outer-spin-button,
  .cp-rgb-field input::-webkit-inner-spin-button {
    -webkit-appearance: none;
    margin: 0;
  }

  .cp-palette {
    display: grid;
    grid-template-columns: repeat(8, 1fr);
    gap: 5px;
    padding-top: 2px;
  }

  .cp-mini-swatch {
    width: 100%;
    aspect-ratio: 1;
    border-radius: 4px;
    border: 1px solid var(--border-subtle);
    padding: 0;
    cursor: pointer;
    transition: transform 100ms ease;
  }

  .cp-mini-swatch:hover {
    transform: scale(1.12);
  }

  .cp-mini-swatch.active {
    box-shadow: 0 0 0 1.5px var(--text-primary);
  }
</style>
