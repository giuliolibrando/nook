<script lang="ts">
  interface Props {
    id: string;
  }

  let { id }: Props = $props();
</script>

<svg class="nav-icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  {#if id === "general" || id === "appearance"}
    <circle cx="8" cy="8" r="6" />
    <circle cx="6.2" cy="6.2" r="0.8" fill="currentColor" stroke="none" />
    <circle cx="9.8" cy="6.2" r="0.8" fill="currentColor" stroke="none" />
    <circle cx="5.6" cy="9.2" r="0.8" fill="currentColor" stroke="none" />
    <path d="M9.5 11.2a1.7 1.7 0 0 0 1.7-1.7c0-.7-.5-1.2-1.1-1.2h-.6" />
  {:else if id === "terminal"}
    <rect x="2" y="2.5" width="12" height="11" rx="2" />
    <path d="M4.8 6.3 7 8.2 4.8 10.1" />
    <path d="M8.5 10.1h2.7" />
  {:else if id === "logging" || id === "shell"}
    <rect x="2" y="2.5" width="12" height="11" rx="2" />
    <path d="M4.5 6h7M4.5 8.5h5M4.5 11h3.5" />
  {:else if id === "network"}
    <circle cx="8" cy="8" r="6" />
    <path d="M2 8h12" />
    <path d="M8 2a9 9 0 0 1 0 12M8 2a9 9 0 0 0 0 12" />
  {:else if id === "secrets"}
    <circle cx="5.8" cy="6.2" r="2.6" />
    <path d="m7.7 8.1 5.8 5.8M11.3 11.7l1.5-1.5M9.7 10.1l1.5-1.5" />
  {:else if id === "monitoring"}
    <path d="M1.8 8.5h2.7l1.6-4.2 2.4 7.4 1.8-4.2h3.9" />
  {:else if id === "shortcuts"}
    <rect x="1.8" y="3.5" width="12.4" height="9" rx="1.6" />
    <path d="M4.2 6.5h1M7 6.5h1M9.8 6.5h2M4.5 9.5h7" />
  {:else if id === "sync"}
    <path d="M13.2 6.6A5.4 5.4 0 0 0 3.6 5M2.8 9.4a5.4 5.4 0 0 0 9.6 1.6" />
    <path d="M3.4 2.4V5H6M12.6 13.6V11H10" />
  {:else if id === "about"}
    <circle cx="8" cy="8" r="6" />
    <path d="M8 7.3v3.5M8 5.2h.01" />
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
