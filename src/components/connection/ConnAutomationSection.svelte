<script lang="ts">
  import { rich, tr } from "../../lib/i18n.svelte";
  import type { ConnectionDetailDto } from "../../lib/types";
  import AutoReplies from "./AutoReplies.svelte";

  interface Props {
    draft: ConnectionDetailDto;
  }

  let { draft = $bindable() }: Props = $props();

  /** Those that open a terminal. */
  const hasTerminal = $derived(!["sftp", "rdp", "vnc", "spice", "web"].includes(draft.protocol));
</script>

<div class="cm-sec-head">
  <h4>{tr("Automation")}</h4>
  <p>{tr("Tasks around a session, and replies to its prompts")}</p>
</div>

<div class="cm-card">
  <div class="cm-card-title">{tr("Connection Hooks")}</div>
  <p class="cm-card-sub">
    {#each rich("Commands receive <1>NOOK_HOST</1>, <2>NOOK_PORT</2>, <3>NOOK_USER</3>, <4>NOOK_NAME</4>, and any local variables defined in the Variables section.") as part}{#if part.tag === 1}<code>{part.text}</code>{:else if part.tag === 2}<code>{part.text}</code>{:else if part.tag === 3}<code>{part.text}</code>{:else if part.tag === 4}<code>{part.text}</code>{:else}{part.text}{/if}{/each}
  </p>

  <label class="hook-fld">
    <span class="hook-lbl">{tr("Pre-Connect Task")}</span>
    <span class="hook-hint">{tr("Runs locally before opening the session. A non-zero exit cancels the connection.")}</span>
    <input
      type="text"
      class="cm-input full"
      placeholder={tr("e.g., wg-quick up wg0 || true")}
      value={draft.pre_connect_command ?? ""}
      oninput={(e) => (draft.pre_connect_command = e.currentTarget.value)}
    />
  </label>

  <label class="hook-fld">
    <span class="hook-lbl">{tr("Post-Disconnect Task")}</span>
    <span class="hook-hint">{tr("Runs locally once after the session exits or closes.")}</span>
    <input
      type="text"
      class="cm-input full"
      placeholder={tr("e.g., notify-send 'Session closed'")}
      value={draft.post_disconnect_command ?? ""}
      oninput={(e) => (draft.post_disconnect_command = e.currentTarget.value)}
    />
  </label>
</div>

{#if hasTerminal}
  <AutoReplies bind:draft />
{/if}

<style>
  .hook-fld {
    display: flex;
    flex-direction: column;
    gap: 5px;
    padding: 12px 14px;
    border-top: 1px solid var(--border-subtle);
  }

  .hook-lbl {
    font-size: 13px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .hook-hint {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  /* Stronger than the width that the wizard gives to every field. */
  .hook-fld .cm-input.full {
    width: 100%;
  }
</style>
