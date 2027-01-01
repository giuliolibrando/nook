<script lang="ts">
  import { tr } from "../../lib/i18n.svelte";
  import { type NotePiece, readNotes } from "../../lib/releaseNotes";
  import { store } from "../../lib/stores.svelte";
  import { visibleText } from "../../lib/visibleText";

  interface Props {
    /** Markdown, as GitHub has it. */
    notes: string;
  }

  let { notes }: Props = $props();

  // The title says only the version, which is above the notes already.
  const blocks = $derived(readNotes(notes).filter((block, n) => n > 0 || block.kind !== "heading"));
</script>

{#snippet line(pieces: NotePiece[])}
  {#each pieces as { kind, text, url }, n (n)}
    {#if kind === "link" && url}
      <button type="button" class="link" title={visibleText(url)} onclick={() => void store.openReleaseUrl(url)}>{visibleText(text)}</button>
    {:else if kind === "bold"}<strong>{text}</strong>
    {:else if kind === "italic"}<em>{text}</em>
    {:else if kind === "code"}<code>{text}</code>
    {:else}{text}{/if}
  {/each}
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_tabindex (so that the arrow keys scroll it) -->
<div class="notes" role="region" aria-label={tr("Release Notes")} tabindex="0">
  {#each blocks as block, n (n)}
    {#if block.kind === "heading"}
      <h4>{@render line(block.pieces)}</h4>
    {:else if block.kind === "paragraph"}
      <p>{@render line(block.pieces)}</p>
    {:else if block.kind === "code"}
      <pre>{block.text}</pre>
    {:else}
      <ul>
        {#each block.items as item, i (i)}
          <li style:margin-left="{item.depth * 18}px">
            <span class="mark" aria-hidden="true">{item.mark}</span>
            <div>{@render line(item.pieces)}</div>
          </li>
        {/each}
      </ul>
    {/if}
  {/each}
</div>

<style>
  .notes {
    max-height: 360px;
    overflow: auto;
    padding-right: 10px;
    font-size: 12.5px;
    line-height: 1.55;
    color: var(--text-secondary);
    overflow-wrap: anywhere;
    user-select: text;
  }

  .notes > :global(:first-child) {
    margin-top: 0;
  }

  h4 {
    margin: 18px 0 6px;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
  }

  p {
    margin: 8px 0;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    gap: 8px;
    margin: 5px 0;
  }

  li > div {
    min-width: 0;
  }

  .mark {
    flex-shrink: 0;
    color: var(--text-muted);
  }

  strong {
    font-weight: 600;
    color: var(--text-primary);
  }

  code,
  pre {
    font-family: var(--font-mono);
    font-size: 11.5px;
    border-radius: 4px;
    background: var(--bg-elevated);
  }

  code {
    padding: 1px 4px;
  }

  pre {
    margin: 8px 0;
    padding: 8px 10px;
    white-space: pre-wrap;
  }

  .link {
    display: inline;
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    color: var(--accent-blue);
    text-align: left;
    cursor: pointer;
  }

  .link:hover {
    text-decoration: underline;
  }
</style>
