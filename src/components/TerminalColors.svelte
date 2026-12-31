<script lang="ts">
  import { resolveTerminalTheme } from "../lib/api";
  import { tr } from "../lib/i18n.svelte";
  import { store } from "../lib/stores.svelte";
  import type { TerminalColorsDto } from "../lib/types";

  interface Props {
    colors: TerminalColorsDto;
    /** Those of the group above, which apply where there is none here. */
    inherited: TerminalColorsDto;
    onchange: (colors: TerminalColorsDto) => void;
  }

  let { colors, inherited, onchange }: Props = $props();

  /** Those of the terminal theme in use. */
  let theme = $state({ background: "#111113", foreground: "#e4e4e7", cursor: "#ff5200" });
  $effect(() => {
    void resolveTerminalTheme(store.settings.terminal_color_theme, store.isDark)
      .then((palette) => {
        if (palette) theme = palette;
      })
      .catch(() => {});
  });

  /** A color as it was typed; the # is often left out. */
  const typed = (text: string): string | null => (/^[0-9a-f]{6}$/i.test(text) ? `#${text}` : text || null);

  const fields = $derived([
    { key: "background" as const, label: tr("Background"), usual: theme.background },
    { key: "foreground" as const, label: tr("Foreground"), usual: theme.foreground },
    { key: "cursor" as const, label: tr("Cursor"), usual: theme.cursor },
  ]);

  /** What the color button can show: it knows no transparency. */
  function swatch(...candidates: (string | null)[]): string {
    return candidates.find((c) => /^#[0-9a-f]{6}/i.test(c ?? ""))?.slice(0, 7) ?? "#000000";
  }
</script>

<div class="colors">
  {#each fields as { key, label, usual } (key)}
    <div class="color">
      <span>{label}</span>
      <div class="inputs">
        <input
          type="color"
          aria-label={tr("{name}: choose a color", { name: label })}
          value={swatch(colors[key], inherited[key], usual)}
          oninput={(e) => onchange({ ...colors, [key]: e.currentTarget.value })}
        />
        <input
          type="text"
          autocapitalize="off"
          autocomplete="off"
          spellcheck="false"
          aria-label={label}
          placeholder={inherited[key] ?? usual}
          value={colors[key] ?? ""}
          oninput={(e) => onchange({ ...colors, [key]: typed(e.currentTarget.value.trim()) })}
        />
      </div>
    </div>
  {/each}
</div>

<style>
  .colors {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 10px;
  }

  .color {
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 12px;
    color: var(--text-muted);
  }

  .inputs {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  input[type="color"] {
    flex: 0 0 30px;
    width: 30px;
    height: 30px;
    padding: 2px;
    border: 1px solid var(--border-subtle);
    border-radius: 6px;
    background: none;
  }

  input[type="text"] {
    flex: 1;
    min-width: 0;
    width: 100%;
    height: 30px;
    padding: 0 9px;
    border: 1px solid var(--border-strong);
    border-radius: 7px;
    background: var(--bg-app);
    color: var(--text-primary);
    font: inherit;
    font-family: var(--font-mono);
  }
</style>
