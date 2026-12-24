<script lang="ts">
  import { listReplyTemplates } from "../../lib/api";
  import { rich, tr } from "../../lib/i18n.svelte";
  import type { ConnectionDetailDto, ReplyTemplateDto } from "../../lib/types";
  import ToggleSwitch from "../settings/ToggleSwitch.svelte";

  let { draft = $bindable() }: { draft: ConnectionDetailDto } = $props();

  let templates = $state<ReplyTemplateDto[]>([]);

  $effect(() => {
    void listReplyTemplates(draft.protocol).then(
      (found) => (templates = found),
      () => (templates = []),
    );
  });

  function templateName(id: string): string {
    switch (id) {
      case "sudo_password":
        return tr("Password for sudo");
      case "login_prompt":
        return tr("User name and password");
      case "press_enter":
        return tr("“Press Enter to continue”");
      case "motd_more":
        return tr("Next page at “--More--”");
      default:
        return id;
    }
  }

  function add(): void {
    draft.expect_rules.push({
      id: crypto.randomUUID(),
      pattern: "",
      response: "",
      priority: 0,
      enabled: true,
      one_shot: true,
    });
  }

  function addTemplate(id: string): void {
    const template = templates.find((t) => t.id === id);
    for (const rule of template?.rules ?? []) {
      if (draft.expect_rules.some((r) => r.pattern === rule.pattern)) continue;
      draft.expect_rules.push({
        ...rule,
        id: crypto.randomUUID(),
        response: rule.response.replaceAll("\n", "\\n"),
      });
    }
  }
</script>

<div class="cm-card">
  <div class="cm-card-title">{tr("Automatic Replies")}</div>
  <p class="cm-card-sub">
    {#each rich("When the last line of the terminal matches the text, a regular expression, Nook types the reply. <1>\\n</1> is Enter; <2>${password}</2> and <3>${username}</3> are those of the connection.") as part}{#if part.tag}<code>{part.text}</code>{:else}{part.text}{/if}{/each}
  </p>

  {#each draft.expect_rules as rule, i (rule.id)}
    <div class="cm-row reply">
      <div class="line">
        <input
          class="cm-input text"
          placeholder={tr("Text to wait for")}
          aria-label={tr("Text to wait for")}
          spellcheck="false"
          autocapitalize="off"
          bind:value={rule.pattern}
        />
        <span class="arrow" aria-hidden="true">→</span>
        <input
          class="cm-input text"
          placeholder={tr("Reply, e.g. yes\\n")}
          aria-label={tr("Reply")}
          spellcheck="false"
          autocapitalize="off"
          value={rule.response.replaceAll("\n", "\\n")}
          oninput={(e) => (rule.response = e.currentTarget.value)}
        />
        <button
          type="button"
          class="cm-icon-x"
          title={tr("Remove")}
          aria-label={tr("Remove")}
          onclick={() => draft.expect_rules.splice(i, 1)}>×</button
        >
      </div>
      <div class="line options">
        <label>
          <input type="checkbox" class="cm-check" bind:checked={rule.one_shot} />
          {tr("Only once per session")}
        </label>
        <ToggleSwitch bind:checked={rule.enabled} ariaLabel={tr("Use this reply")} />
      </div>
    </div>
  {:else}
    <div class="cm-empty-well">{tr("No automatic replies")}</div>
  {/each}

  <div class="cm-row">
    <select
      class="cm-select"
      aria-label={tr("Add a ready-made reply")}
      value=""
      onchange={(e) => {
        addTemplate(e.currentTarget.value);
        e.currentTarget.value = "";
      }}
    >
      <option value="">{tr("Add a ready-made reply…")}</option>
      {#each templates as template (template.id)}
        <option value={template.id}>{templateName(template.id)}</option>
      {/each}
    </select>
    <button type="button" class="cm-btn-sec" onclick={add}>{tr("Add Reply")}</button>
  </div>
</div>

<style>
  .cm-row.reply.reply {
    flex-direction: column;
    align-items: stretch;
    gap: 7px;
  }

  .line {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .reply .line .text {
    flex: 1;
    width: auto;
    min-width: 0;
    font-family: var(--font-mono);
    font-size: 12px;
  }

  .options {
    justify-content: space-between;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .options label {
    display: flex;
    align-items: center;
    gap: 7px;
  }

  .arrow {
    color: var(--text-muted);
  }
</style>
