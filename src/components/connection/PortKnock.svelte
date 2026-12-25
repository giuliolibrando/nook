<script lang="ts">
  import { tr } from "../../lib/i18n.svelte";
  import { isKnockSequence } from "../../lib/protocol";
  import type { ConnectionDetailDto } from "../../lib/types";
  import NumberStepper from "../settings/NumberStepper.svelte";

  let { draft = $bindable(), jumps = false }: { draft: ConnectionDetailDto; jumps?: boolean } =
    $props();

  const sequence = $derived(draft.port_knock_sequence?.trim() ?? "");
</script>

<div class="cm-row">
  <div class="cm-meta">
    <strong>{tr("Port Knocking")}</strong>
    <span>{tr("Ports to knock at before connecting, in order. Add /udp to one that wants UDP.")}</span>
    {#if sequence && !isKnockSequence(sequence)}
      <span class="problem" role="alert">{tr("Enter port numbers with a comma between them, such as 7000, 8000/udp, 9000")}</span>
    {:else if sequence && jumps}
      <span class="problem">{tr("Not used with a jump host: the knocks would come from this computer. Set them in the connection of the jump host.")}</span>
    {/if}
  </div>
  <input
    type="text"
    class="cm-input"
    placeholder="7000, 8000/udp, 9000"
    aria-label={tr("Port Knocking")}
    spellcheck="false"
    autocapitalize="off"
    value={draft.port_knock_sequence ?? ""}
    oninput={(e) => (draft.port_knock_sequence = e.currentTarget.value || null)}
  />
</div>
{#if sequence}
  <div class="cm-row">
    <div class="cm-meta">
      <strong>{tr("Pause Between Knocks")}</strong>
      <span>{tr("In milliseconds")}</span>
    </div>
    <NumberStepper
      bind:value={draft.port_knock_delay_ms}
      min={0}
      max={10000}
      step={50}
      ariaLabel={tr("Pause Between Knocks")}
    />
  </div>
  <div class="cm-row">
    <div class="cm-meta">
      <strong>{tr("Pause Before Connecting")}</strong>
      <span>{tr("In milliseconds, for the server to open its port")}</span>
    </div>
    <NumberStepper
      bind:value={draft.port_knock_settle_ms}
      min={0}
      max={30000}
      step={50}
      ariaLabel={tr("Pause Before Connecting")}
    />
  </div>
{/if}

<style>
  .cm-meta .problem {
    color: var(--status-amber);
  }
</style>
