<script lang="ts">
  import { tr } from "../lib/i18n.svelte";
  import { isCloudProtocol } from "../lib/protocol";
  import { store } from "../lib/stores.svelte";
  import type { AppTab, ConnectionDto } from "../lib/types";

  interface Props {
    conn?: ConnectionDto | null;
    /** The tab that the menu is of, if it is the menu of a tab. */
    tab?: AppTab;
    /** Closes the menu that these entries are in. */
    onclose: () => void;
  }

  let { conn = null, tab, onclose }: Props = $props();

  const address = $derived.by(() => {
    if (!conn?.host || isCloudProtocol(conn.protocol)) return "";
    return `${conn.host.includes(":") ? `[${conn.host}]` : conn.host}:${conn.port}`;
  });
</script>

{#snippet row(label: string, value: string, copy: () => Promise<void>)}
  <button
    type="button"
    class="ctx-item"
    onclick={() => {
      // Started first: what it copies is gone with the menu.
      void copy();
      onclose();
    }}
  >
    <span class="lbl">{label}</span>
    {#if value}<span class="value" title={value}>{value}</span>{/if}
  </button>
{/snippet}

<!-- What the menus of a tab and of a connection offer under Copy. On the right is what is copied. -->
{#if tab?.kind === "terminal"}
  {@render row(tr("Selected Text"), "", () => store.copyTabSelection(tab.id))}
  <div class="ctx-sep"></div>
{/if}
{#if conn}
  {#if conn.host}
    {@render row(tr("Address"), conn.host, () => store.copyText(tr("host"), conn.host))}
  {/if}
  {#if address}
    {@render row(tr("Address and Port"), address, () => store.copyText(tr("host:port"), address))}
  {/if}
  {#if conn.username}
    {@render row(tr("Username"), conn.username, () => store.copyText(tr("username"), conn.username ?? ""))}
  {/if}
  {@render row(tr("Password"), "", () => store.copyConnectionPassword(conn))}
  <div class="ctx-sep"></div>
  {@render row(tr("Command to Connect"), "", () => store.copyConnectionCommand(conn))}
{/if}
{#if tab}
  {@render row(tr("Tab Title"), tab.title, () => store.copyText(tr("tab title"), tab.title))}
{:else if conn}
  {@render row(tr("Name"), conn.name, () => store.copyText(tr("name"), conn.name))}
{/if}

<style>
  .ctx-item {
    width: 100%;
    height: 30px;
    padding: 0 9px;
    border-radius: 6px;
    display: flex;
    align-items: center;
    gap: 18px;
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 450;
    text-align: left;
    transition: background-color 90ms ease;
  }

  .ctx-item:hover {
    background: var(--bg-active-row);
  }

  .lbl {
    flex: 1;
    white-space: nowrap;
  }

  .value {
    max-width: 190px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 11px;
    font-family: var(--font-mono);
    color: var(--text-muted);
  }

  .ctx-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 4px 6px;
  }
</style>
