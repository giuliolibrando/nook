<script lang="ts">
  interface Props {
    id: string;
  }

  let { id }: Props = $props();
</script>

<svg class="nav-icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  {#if id === "appearance"}
    <circle cx="8" cy="8" r="6" />
    <circle cx="6.2" cy="6.2" r="0.8" fill="currentColor" stroke="none" />
    <circle cx="9.8" cy="6.2" r="0.8" fill="currentColor" stroke="none" />
    <circle cx="5.6" cy="9.2" r="0.8" fill="currentColor" stroke="none" />
    <path d="M9.5 11.2a1.7 1.7 0 0 0 1.7-1.7c0-.7-.5-1.2-1.1-1.2h-.6" />
  {:else if id === "window"}
    <rect x="2" y="2.5" width="12" height="11" rx="2" />
    <path d="M2 6h12" />
    <path d="M6.5 2.5V6" />
  {:else if id === "shortcuts"}
    <rect x="1.8" y="3.5" width="12.4" height="9" rx="1.8" />
    <path d="M4.5 6.5h1M7.5 6.5h1M10.5 6.5h1M4.5 9.5h7" />
  {:else if id === "terminal"}
    <rect x="2" y="2.5" width="12" height="11" rx="2" />
    <path d="M4.8 6.3 7 8.2 4.8 10.1" />
    <path d="M8.5 10.1h2.7" />
  {:else if id === "behavior"}
    <path d="M2.5 5h11M2.5 11h11" />
    <circle cx="6" cy="5" r="1.5" fill="var(--bg-sidebar)" />
    <circle cx="10.5" cy="11" r="1.5" fill="var(--bg-sidebar)" />
  {:else if id === "shell"}
    <rect x="2" y="2.5" width="12" height="11" rx="2" />
    <path d="M4.5 6h7M4.5 8.5h5M4.5 11h3.5" />
  {:else if id === "clients"}
    <rect x="2" y="2.5" width="12" height="8.5" rx="1.6" />
    <path d="M5.5 13.5h5M8 11v2.5" />
  {:else if id === "network"}
    <circle cx="8" cy="8" r="6" />
    <path d="M2 8h12" />
    <path d="M8 2a9 9 0 0 1 0 12M8 2a9 9 0 0 0 0 12" />
  {:else if id === "secrets"}
    <circle cx="5.8" cy="6.2" r="2.6" />
    <path d="m7.7 8.1 5.8 5.8M11.3 11.7l1.5-1.5M9.7 10.1l1.5-1.5" />
  {:else if id === "monitoring"}
    <path d="M1.8 8.5h2.7l1.6-4.2 2.4 7.4 1.8-4.2h3.9" />
  {:else if id === "sync"}
    <path d="M4.5 12h7.3a2.7 2.7 0 0 0 .5-5.35A4.2 4.2 0 0 0 4.2 5.6 2.8 2.8 0 0 0 4.5 12Z" />
  {:else}
    <rect x="2" y="3" width="12" height="3" rx="1" />
    <path d="M3.2 6v6.2a1.3 1.3 0 0 0 1.3 1.3h7a1.3 1.3 0 0 0 1.3-1.3V6" />
    <path d="M6.4 9.2h3.2" />
  {/if}
</svg>

<style>
  .nav-icon {
    width: 15px;
    height: 15px;
    flex-shrink: 0;
  }
</style>
