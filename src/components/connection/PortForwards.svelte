<script lang="ts">
  import { tr } from "../../lib/i18n.svelte";
  import type { ConnectionDetailDto, PortForwardDto } from "../../lib/types";

  let { draft = $bindable() }: { draft: ConnectionDetailDto } = $props();

  const KINDS: { id: PortForwardDto["direction"]; label: string; hint: string }[] = $derived([
    {
      id: "local",
      label: tr("Local (-L)"),
      hint: tr("A port of this computer leads to an address that the server can reach"),
    },
    {
      id: "remote",
      label: tr("Remote (-R)"),
      hint: tr("A port of the server leads to an address that this computer can reach"),
    },
    {
      id: "dynamic",
      label: tr("SOCKS proxy (-D)"),
      hint: tr("Programs that use this port as a SOCKS5 proxy go out from the server"),
    },
  ]);

  function add(): void {
    draft.ssh_port_forwards.push({
      direction: "local",
      local_port: 0,
      remote_host: "localhost",
      remote_port: 0,
    });
  }

  function portOf(text: string): number {
    const port = Number(text);
    return Number.isInteger(port) && port > 0 && port <= 65535 ? port : 0;
  }
</script>

<div class="cm-card">
  <div class="cm-card-title">{tr("Port Forwarding")}</div>

  {#each draft.ssh_port_forwards as forward, i (i)}
    <div class="cm-row forward">
      <div class="line">
        <select class="cm-select kind" aria-label={tr("Kind of forwarding")} bind:value={forward.direction}>
          {#each KINDS as kind (kind.id)}
            <option value={kind.id}>{kind.label}</option>
          {/each}
        </select>
        <input
          class="cm-input port"
          inputmode="numeric"
          maxlength="5"
          placeholder={tr("Port")}
          aria-label={tr("Port to listen on")}
          value={forward.local_port || ""}
          onchange={(e) => {
            forward.local_port = portOf(e.currentTarget.value);
            e.currentTarget.value = String(forward.local_port || "");
          }}
        />
        {#if forward.direction !== "dynamic"}
          <span class="arrow" aria-hidden="true">→</span>
          <input
            class="cm-input host"
            placeholder={tr("Host")}
            aria-label={tr("Destination host")}
            spellcheck="false"
            autocapitalize="off"
            bind:value={forward.remote_host}
          />
          <input
            class="cm-input port"
            inputmode="numeric"
            maxlength="5"
            placeholder={tr("Port")}
            aria-label={tr("Destination port")}
            value={forward.remote_port || ""}
            onchange={(e) => {
              forward.remote_port = portOf(e.currentTarget.value);
              e.currentTarget.value = String(forward.remote_port || "");
            }}
          />
        {/if}
        <button
          type="button"
          class="cm-icon-x"
          title={tr("Remove")}
          aria-label={tr("Remove")}
          onclick={() => draft.ssh_port_forwards.splice(i, 1)}>×</button
        >
      </div>
      <span class="hint">{KINDS.find((k) => k.id === forward.direction)?.hint}</span>
    </div>
  {:else}
    <div class="cm-empty-well">{tr("No forwarded ports")}</div>
  {/each}

  <div class="cm-row">
    <div class="cm-meta">
      <span>{tr("The ports are open while a terminal of this connection is.")}</span>
    </div>
    <button type="button" class="cm-btn-sec" onclick={add}>{tr("Add Port")}</button>
  </div>
</div>

<style>
  .cm-row.forward.forward {
    flex-direction: column;
    align-items: stretch;
    gap: 5px;
  }

  .line {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .forward .line .kind {
    width: 160px;
  }

  .forward .line .port {
    width: 72px;
  }

  .forward .line .host {
    flex: 1;
    width: auto;
    min-width: 0;
  }

  .line .cm-icon-x {
    margin-left: auto;
  }

  .arrow,
  .hint {
    color: var(--text-muted);
    font-size: 11.5px;
  }
</style>
