<script lang="ts">
  import type { Snippet } from "svelte";
  import { ROW_HEIGHT, waits, whenNear } from "../lib/rowBlocks";

  /** Rows of a long list, made when they come near the part on screen. */
  let { count, total, children }: { count: number; total: number; children: Snippet } = $props();

  let near = $state(false);
</script>

{#if near || !waits(total)}
  {@render children()}
{:else}
  <div data-rows-later style="height: {count * ROW_HEIGHT}px" {@attach whenNear(() => (near = true))}></div>
{/if}
