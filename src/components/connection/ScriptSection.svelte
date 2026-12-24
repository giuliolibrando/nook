<script lang="ts">
  import { tr } from "../../lib/i18n.svelte";
  import type { FolderDto } from "../../lib/types";
  import NumberStepper from "../settings/NumberStepper.svelte";

  interface Props {
    part: "command" | "output";
    folder: FolderDto;
  }

  let { part, folder = $bindable() }: Props = $props();

  const EXAMPLE = `[
  {
    "name": "web-01",
    "host": "192.0.2.10",
    "username": "admin",
    "group": "Web/Production"
  },
  {
    "name": "desktop-01",
    "host": "192.0.2.20",
    "protocol": "rdp"
  }
]`;

  const FIELDS = $derived([
    ["name, host", tr("Required")],
    ["protocol", tr("ssh when missing; also rdp, vnc, telnet and the others")],
    ["port, username, description, icon", tr("As in a connection")],
    ["group", tr("A folder, or several with / between them")],
    ["tags", tr("A list of words")],
    ["inherit_credentials", tr("true to log in with the password and key of the parent group")],
    ["jump_host", tr("The name of another entry to go through")],
  ]);
</script>

{#if part === "command"}
  <div class="cm-card">
    <div class="cm-card-title">{tr("Script")}</div>
    <p class="cm-card-sub">
      {tr("Runs on this computer at every refresh. The hosts it prints as JSON become the connections of this folder.")}
    </p>
    <div class="cm-row top">
      <div class="cm-meta"><strong>{tr("Command")}</strong></div>
      <textarea
        class="cm-input command"
        aria-label={tr("Command")}
        rows="4"
        spellcheck="false"
        autocapitalize="off"
        placeholder={tr("python3 ~/scripts/inventory.py")}
        bind:value={folder.script}
      ></textarea>
    </div>
    <div class="cm-row">
      <div class="cm-meta"><strong>{tr("Working Directory")}</strong></div>
      <input
        type="text"
        class="cm-input lg"
        aria-label={tr("Working Directory")}
        placeholder={tr("optional, such as ~/scripts")}
        value={folder.working_directory ?? ""}
        oninput={(e) => (folder.working_directory = e.currentTarget.value)}
      />
    </div>
    <div class="cm-row">
      <div class="cm-meta"><strong>{tr("Timeout (seconds)")}</strong></div>
      <NumberStepper bind:value={folder.timeout_secs} min={1} max={600} ariaLabel={tr("Timeout")} />
    </div>
  </div>
{:else}
  <div class="cm-card">
    <div class="cm-card-title">{tr("What the Script Prints")}</div>
    <p class="cm-card-sub">{tr("A JSON list with one entry for each host, and nothing else.")}</p>
    <pre>{EXAMPLE}</pre>
  </div>
  <div class="cm-card">
    <div class="cm-card-title">{tr("Fields")}</div>
    {#each FIELDS as [names, meaning] (names)}
      <div class="cm-row">
        <div class="cm-meta"><strong class="names">{names}</strong></div>
        <span class="meaning">{meaning}</span>
      </div>
    {/each}
  </div>
{/if}

<style>
  .top {
    align-items: flex-start;
  }

  .cm-card .cm-row .cm-input.command {
    width: 420px;
    height: auto;
    padding: 8px 10px;
    font-family: var(--font-mono);
    font-size: 12px;
    line-height: 1.45;
    resize: vertical;
  }

  pre {
    margin: 4px 16px 14px;
    padding: 11px 14px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-family: var(--font-mono);
    font-size: 12px;
    line-height: 1.45;
    user-select: text;
  }

  .names {
    font-family: var(--font-mono);
  }

  .meaning {
    flex: 0 1 340px;
    font-size: 12px;
    color: var(--text-muted);
  }
</style>
