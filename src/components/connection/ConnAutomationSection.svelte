<script lang="ts">
  import type { ConnectionDetailDto } from "../../lib/types";

  interface Props {
    draft: ConnectionDetailDto;
  }

  let { draft = $bindable() }: Props = $props();
</script>

<div class="cm-sec-head">
  <h4>Automation</h4>
  <p>Shell hooks executed before connecting and after disconnecting</p>
</div>

<div class="cm-card">
  <div class="cm-card-title">Connection Hooks</div>
  <p class="cm-card-sub">
    Commands receive <code>NOOK_HOST</code>, <code>NOOK_PORT</code>, <code>NOOK_USER</code>, <code>NOOK_NAME</code>, and any local variables defined in the Variables section.
  </p>

  <label class="hook-fld">
    <span class="hook-lbl">Pre-Connect Task</span>
    <span class="hook-hint">Runs locally before opening the session. A non-zero exit cancels the connection.</span>
    <input
      type="text"
      class="cm-input full"
      placeholder="e.g., wg-quick up wg0 || true"
      value={draft.pre_connect_command ?? ""}
      oninput={(e) => (draft.pre_connect_command = e.currentTarget.value)}
    />
  </label>

  <label class="hook-fld">
    <span class="hook-lbl">Post-Disconnect Task</span>
    <span class="hook-hint">Runs locally once after the session exits or closes.</span>
    <input
      type="text"
      class="cm-input full"
      placeholder="e.g., notify-send 'Session closed'"
      value={draft.post_disconnect_command ?? ""}
      oninput={(e) => (draft.post_disconnect_command = e.currentTarget.value)}
    />
  </label>
</div>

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

  .cm-input.full {
    width: 100%;
  }
</style>
