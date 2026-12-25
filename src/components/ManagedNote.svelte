<script lang="ts">
  import { tr } from "../lib/i18n.svelte";

  /** Says that a rule of an administrator decides here, when `when` holds. */
  let { when }: { when: boolean } = $props();
</script>

{#if when}
  <span class="managed">
    <svg viewBox="0 0 16 16" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true">
      <rect x="3.5" y="7.2" width="9" height="6.4" rx="1.4" />
      <path d="M5.5 7.2V5.3a2.5 2.5 0 0 1 5 0v1.9" />
    </svg>
    {tr("Managed by your organization")}
  </span>
{/if}

<style>
  .managed svg {
    vertical-align: -1px;
  }
</style>
