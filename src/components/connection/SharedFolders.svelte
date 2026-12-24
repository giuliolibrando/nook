<script lang="ts">
  import { pickDirectory } from "../../lib/api";
  import { tr } from "../../lib/i18n.svelte";
  import { store } from "../../lib/stores.svelte";
  import type { ConnectionDetailDto } from "../../lib/types";

  let { draft = $bindable() }: { draft: ConnectionDetailDto } = $props();

  async function choose(index: number | null): Promise<void> {
    try {
      const path = await pickDirectory(tr("Choose the folder to share"));
      if (!path) return;
      if (index !== null) {
        draft.rdp_shared_folders[index].path = path;
        return;
      }
      const name = path.split(/[\\/]/).filter(Boolean).at(-1) ?? "Nook";
      draft.rdp_shared_folders.push({ path, name });
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }
</script>

<div class="cm-card">
  <div class="cm-card-title">{tr("Shared Folders")}</div>

  {#each draft.rdp_shared_folders as folder, i (i)}
    <div class="cm-row folder">
      <input
        class="cm-input name"
        placeholder={tr("Name")}
        aria-label={tr("Name of the drive in the session")}
        bind:value={folder.name}
      />
      <input
        class="cm-input path"
        placeholder={tr("Folder")}
        aria-label={tr("Folder of this computer")}
        spellcheck="false"
        autocapitalize="off"
        bind:value={folder.path}
      />
      <button type="button" class="cm-btn-sec" onclick={() => void choose(i)}>{tr("Browse…")}</button>
      <button
        type="button"
        class="cm-icon-x"
        title={tr("Remove")}
        aria-label={tr("Remove")}
        onclick={() => draft.rdp_shared_folders.splice(i, 1)}>×</button
      >
    </div>
  {:else}
    <div class="cm-empty-well">{tr("No shared folders")}</div>
  {/each}

  <div class="cm-row">
    <div class="cm-meta">
      <span>{tr("The remote computer sees them as drives, and can read, change and delete the files in them.")}</span>
    </div>
    <button type="button" class="cm-btn-sec" onclick={() => void choose(null)}>{tr("Add Folder…")}</button>
  </div>
</div>

<style>
  .cm-row.folder.folder {
    gap: 8px;
  }

  .cm-row.folder .name {
    width: 130px;
  }

  .cm-row.folder .path {
    flex: 1;
    width: auto;
    min-width: 0;
  }
</style>
