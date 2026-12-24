<script lang="ts">
  import { getMcpCommand } from "../lib/api";
  import { tr } from "../lib/i18n.svelte";
  import { store } from "../lib/stores.svelte";
  import type { McpCommandDto } from "../lib/types";

  let command = $state<McpCommandDto | null>(null);
  let error = $state<string | null>(null);

  $effect(() => {
    void getMcpCommand().then(
      (found) => (command = found),
      (err) => (error = err instanceof Error ? err.message : String(err)),
    );
  });

  const setups = $derived(
    command
      ? [
          {
            name: "Claude Code",
            hint: tr("Run this command once in a terminal"),
            text: `claude mcp add --scope user nook -- "${command.program}" ${command.args.join(" ")}`,
          },
          {
            name: tr("Other assistants"),
            hint: tr("Add this to the MCP servers in their settings"),
            text: JSON.stringify(
              { mcpServers: { nook: { command: command.program, args: command.args } } },
              null,
              2,
            ),
          },
        ]
      : [],
  );
</script>

<div class="setups">
  {#if error}
    <p class="hint">{error}</p>
  {/if}
  {#each setups as setup (setup.name)}
    <div class="setup">
      <div class="head">
        <strong>{setup.name}</strong>
        <span class="hint">{setup.hint}</span>
        <button
          type="button"
          aria-label={tr("Copy the setup for {name}", { name: setup.name })}
          onclick={() => void store.copyText(tr("MCP setup"), setup.text)}>{tr("Copy")}</button
        >
      </div>
      <pre>{setup.text}</pre>
    </div>
  {/each}
</div>

<style>
  .setups {
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
  }

  .head {
    display: flex;
    align-items: baseline;
    gap: 8px;
    margin-bottom: 5px;
    font-size: 12.5px;
    color: var(--text-primary);
  }

  .head strong {
    font-weight: 500;
  }

  .hint {
    margin: 0;
    flex: 1;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .head button {
    height: 24px;
    padding: 0 10px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    color: var(--text-primary);
    font-size: 11.5px;
  }

  pre {
    margin: 0;
    padding: 8px 10px;
    border-radius: 7px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    font-family: var(--font-mono);
    font-size: 11.5px;
    color: var(--text-secondary);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
    -webkit-user-select: text;
  }
</style>
