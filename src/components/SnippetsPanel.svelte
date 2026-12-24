<script lang="ts">
  import { rich, tr, trn } from "../lib/i18n.svelte";
  import { onDestroy, untrack } from "svelte";
  import { dialogs } from "../lib/dialogs.svelte";
  import { store } from "../lib/stores.svelte";
  import type { ScriptDto, SnippetDto } from "../lib/types";

  const DEFAULT_FOLDER = "General";

  function folderLabel(folder: string): string {
    return folder === DEFAULT_FOLDER ? tr("General") : folder;
  }

  const STORAGE_KEY = "nook.snippetFolders";
  const SCRIPT_STORAGE_KEY = "nook.scriptFolders";

  function loadStoredFolders(key = STORAGE_KEY): string[] {
    try {
      const raw = typeof localStorage !== "undefined" ? localStorage.getItem(key) : null;
      if (!raw) return [];
      const parsed = JSON.parse(raw);
      return Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === "string") : [];
    } catch {
      return [];
    }
  }

  function saveStoredFolders(folders: string[], key = STORAGE_KEY): void {
    try {
      if (typeof localStorage !== "undefined") {
        localStorage.setItem(key, JSON.stringify(folders));
      }
    } catch {
      // Ignore storage quota errors.
    }
  }

  let activeTab = $state<"snippets" | "scripts">("snippets");
  let query = $state("");
  let editorOpen = $state(false);
  /** The fields of the two editors as they were opened, to tell whether something changed. */
  let savedSnippetFields = $state("");
  let savedScriptFields = $state("");
  let folderEditorOpen = $state(false);

  // Scripts (.sh, .py, .yml/.yaml) state
  type ScriptTypeChoice = "bash" | "python" | "ansible";

  const SCRIPT_TEMPLATES: Record<
    ScriptTypeChoice,
    { label: string; ext: string; placeholder: string; template: string }
  > = {
    bash: {
      label: "Bash (.sh)",
      ext: ".sh",
      get placeholder() { return tr("e.g. backup.sh"); },
      template: "#!/usr/bin/env bash\nset -euo pipefail\n\n",
    },
    python: {
      label: "Python (.py)",
      ext: ".py",
      get placeholder() { return tr("e.g. check_hosts.py"); },
      template: "#!/usr/bin/env python3\n\n",
    },
    ansible: {
      label: "Ansible (.yml)",
      ext: ".yml",
      get placeholder() { return tr("e.g. deploy.yml"); },
      template:
        "---\n- name: Playbook\n  hosts: all\n  tasks:\n    - name: Ping\n      ansible.builtin.ping:\n",
    },
  };

  let scriptEditorOpen = $state(false);
  let scriptIdInput = $state("");
  let scriptTypeInput = $state<ScriptTypeChoice>("bash");
  let scriptCategoryInput = $state("");
  let scriptContentInput = $state("");
  let editingScriptId = $state<string | null>(null);
  let collapsedScriptFolders = $state<Record<string, boolean>>({});
  let customScriptFolders = $state<string[]>(loadStoredFolders(SCRIPT_STORAGE_KEY));
  let scriptBusy = $state(false);
  let newFolderName = $state("");
  let customFolders = $state<string[]>(loadStoredFolders());
  let collapsedFolders = $state<Record<string, boolean>>({});
  let folderMenu = $state<{ x: number; y: number; folder: string } | null>(null);
  let renamingFolder = $state<string | null>(null);
  let renameFolderValue = $state("");

  let editingId = $state<string | null>(null);
  let name = $state("");
  let category = $state("");
  let creatingInlineFolder = $state(false);
  let command = $state("");
  let description = $state("");
  let tagsInput = $state("");
  let confirmBeforeRun = $state(false);
  let busy = $state(false);

  const allFolders = $derived.by(() => {
    const set = new Set<string>(customFolders);
    for (const s of store.snippets) {
      const cat = s.category?.trim();
      if (cat) set.add(cat);
    }
    return Array.from(set).sort((a, b) => a.localeCompare(b));
  });

  const filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return store.snippets;
    return store.snippets.filter(
      (s) =>
        s.name.toLowerCase().includes(q) ||
        s.command.toLowerCase().includes(q) ||
        (s.category?.toLowerCase().includes(q) ?? false) ||
        (s.description?.toLowerCase().includes(q) ?? false),
    );
  });

  function scriptKindLabel(sc: ScriptDto): string {
    switch (sc.kind) {
      case "bash":
        return "Bash";
      case "python":
        return "Python";
      case "ansible":
        return "Ansible";
      default:
        return tr("Script");
    }
  }

  function extractScriptCategory(content: string): string {
    // Check the first 3 lines so a shebang (`#!...`) or YAML `---` can stay on line 1.
    const head = content.split(/\r?\n/).slice(0, 3).join("\n");
    const match = /^\s*#\s*(?:category|folder)\s*:\s*(.+?)\s*$/im.exec(head);
    return match?.[1]?.trim() || DEFAULT_FOLDER;
  }

  function stripScriptCategoryHeader(content: string): string {
    const lines = content.split(/\r?\n/);
    const out: string[] = [];
    let removed = false;
    for (let i = 0; i < lines.length; i++) {
      if (!removed && i < 3 && /^\s*#\s*(?:category|folder)\s*:/i.test(lines[i])) {
        removed = true;
        continue;
      }
      out.push(lines[i]);
    }
    return out.join("\n");
  }

  function formatBytes(content: string): string {
    const bytes = new TextEncoder().encode(content).length;
    if (bytes < 1024) return `${bytes} B`;
    return `${(bytes / 1024).toFixed(1)} KB`;
  }

  const filteredScripts = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return store.scripts;
    return store.scripts.filter(
      (sc) =>
        sc.id.toLowerCase().includes(q) ||
        sc.content.toLowerCase().includes(q) ||
        extractScriptCategory(sc.content).toLowerCase().includes(q),
    );
  });

  const allScriptFolders = $derived.by(() => {
    const set = new Set<string>(customScriptFolders);
    for (const sc of store.scripts) {
      const cat = extractScriptCategory(sc.content);
      if (cat !== DEFAULT_FOLDER) set.add(cat);
    }
    return Array.from(set).sort((a, b) => a.localeCompare(b));
  });

  function withScriptCategory(content: string, folder: string | null): string {
    const body = stripScriptCategoryHeader(content);
    if (!folder || folder === DEFAULT_FOLDER) return body;
    const lines = body.split(/\r?\n/);
    // Keep shebang (`#!`) or YAML document start (`---`) on line 1.
    if (lines.length > 0 && (lines[0].startsWith("#!") || lines[0].trim() === "---")) {
      return [lines[0], `# category: ${folder}`, ...lines.slice(1)].join("\n");
    }
    return `# category: ${folder}\n${body}`;
  }

  const groupedScriptFolders = $derived.by(() => {
    const map = new Map<string, ScriptDto[]>();
    if (!query.trim()) {
      for (const f of customScriptFolders) {
        if (!map.has(f)) map.set(f, []);
      }
    }
    for (const sc of filteredScripts) {
      const cat = extractScriptCategory(sc.content);
      const list = map.get(cat) ?? [];
      list.push(sc);
      map.set(cat, list);
    }
    return Array.from(map.entries())
      .map(([folder, items]) => ({ folder, items }))
      .sort((a, b) => {
        if (a.folder === DEFAULT_FOLDER) return 1;
        if (b.folder === DEFAULT_FOLDER) return -1;
        return a.folder.localeCompare(b.folder);
      });
  });

  function isScriptFolderOpen(folder: string): boolean {
    if (query.trim().length > 0) return true;
    return !collapsedScriptFolders[folder];
  }

  function toggleScriptFolder(folder: string): void {
    collapsedScriptFolders = {
      ...collapsedScriptFolders,
      [folder]: !collapsedScriptFolders[folder],
    };
  }

  function confirmDiscard(name: string): Promise<boolean> {
    return dialogs.confirm({
      title: tr("Discard unsaved changes?"),
      message: tr("The changes to \"{name}\" have not been saved.", { name }),
      confirmLabel: tr("Discard"),
      cancelLabel: tr("Keep Editing"),
      danger: true,
    });
  }

  const scriptFields = (): string => JSON.stringify([scriptIdInput, scriptCategoryInput, scriptContentInput]);
  const snippetFields = (): string =>
    JSON.stringify([name, category, command, description, tagsInput, confirmBeforeRun]);
  const scriptName = (): string => scriptIdInput.trim() || tr("New Script");
  const snippetName = (): string => name.trim() || tr("New Snippet");
  const scriptUnsaved = (): boolean => scriptEditorOpen && scriptFields() !== savedScriptFields;
  const snippetUnsaved = (): boolean => editorOpen && snippetFields() !== savedSnippetFields;

  /** Whether the text in the editor may be replaced: nothing is lost, or the user agrees. */
  const mayLeaveScript = async (): Promise<boolean> => !scriptUnsaved() || confirmDiscard(scriptName());
  const mayLeaveSnippet = async (): Promise<boolean> => !snippetUnsaved() || confirmDiscard(snippetName());

  /** The panel goes away when another one is shown: what is not saved waits in the store. */
  function keepDraft(): void {
    const script = scriptUnsaved();
    const snippet = snippetUnsaved();
    store.libraryDraft =
      script || snippet
        ? {
            names: [...(script ? [scriptName()] : []), ...(snippet ? [snippetName()] : [])],
            tab: activeTab,
            script: script
              ? {
                  id: editingScriptId,
                  type: scriptTypeInput,
                  name: scriptIdInput,
                  category: scriptCategoryInput,
                  content: scriptContentInput,
                  saved: savedScriptFields,
                }
              : null,
            snippet: snippet
              ? {
                  id: editingId,
                  name,
                  category,
                  command,
                  description,
                  tags: tagsInput,
                  confirmBeforeRun,
                  saved: savedSnippetFields,
                }
              : null,
          }
        : null;
  }

  function restoreDraft(): void {
    const draft = store.libraryDraft;
    if (!draft) return;
    activeTab = draft.tab;
    if (draft.script) {
      editingScriptId = draft.script.id;
      scriptTypeInput = draft.script.type;
      scriptIdInput = draft.script.name;
      scriptCategoryInput = draft.script.category;
      scriptContentInput = draft.script.content;
      savedScriptFields = draft.script.saved;
      scriptEditorOpen = true;
    }
    if (draft.snippet) {
      editingId = draft.snippet.id;
      name = draft.snippet.name;
      category = draft.snippet.category;
      command = draft.snippet.command;
      description = draft.snippet.description;
      tagsInput = draft.snippet.tags;
      confirmBeforeRun = draft.snippet.confirmBeforeRun;
      savedSnippetFields = draft.snippet.saved;
      creatingInlineFolder = category !== "" && !allFolders.includes(category);
      editorOpen = true;
    }
  }

  untrack(restoreDraft);
  $effect(keepDraft);

  async function startNewScript(prefillFolder = ""): Promise<void> {
    if (scriptUnsaved() && !(await mayLeaveScript())) return;
    editingScriptId = null;
    scriptTypeInput = "bash";
    scriptIdInput = "";
    scriptCategoryInput = prefillFolder;
    scriptContentInput = SCRIPT_TEMPLATES.bash.template;
    savedScriptFields = scriptFields();
    folderEditorOpen = false;
    scriptEditorOpen = true;
  }

  function selectScriptType(nextType: ScriptTypeChoice): void {
    const prevTemplate = SCRIPT_TEMPLATES[scriptTypeInput].template;
    const unsaved = scriptUnsaved();
    scriptTypeInput = nextType;
    if (!editingScriptId && (!scriptContentInput.trim() || scriptContentInput === prevTemplate)) {
      scriptContentInput = SCRIPT_TEMPLATES[nextType].template;
    }
    if (!unsaved) savedScriptFields = scriptFields();
  }

  async function startEditScript(sc: ScriptDto): Promise<void> {
    if (scriptUnsaved() && !(await mayLeaveScript())) return;
    editingScriptId = sc.id;
    scriptIdInput = sc.id;
    scriptTypeInput =
      sc.kind === "python" || sc.kind === "ansible" ? sc.kind : "bash";
    const cat = extractScriptCategory(sc.content);
    scriptCategoryInput = cat === DEFAULT_FOLDER ? "" : cat;
    scriptContentInput = stripScriptCategoryHeader(sc.content);
    savedScriptFields = scriptFields();
    folderEditorOpen = false;
    scriptEditorOpen = true;
  }

  function closeScriptEditor(): void {
    scriptEditorOpen = false;
    store.expandedScript = null;
  }

  async function cancelScript(): Promise<void> {
    if (await mayLeaveScript()) closeScriptEditor();
  }

  async function cancelSnippet(): Promise<void> {
    if (await mayLeaveSnippet()) editorOpen = false;
  }

  function expandScript(): void {
    store.expandedScript = {
      get name() { return scriptIdInput; },
      set name(value) {
        scriptIdInput = value;
      },
      get content() { return scriptContentInput; },
      set content(value) {
        scriptContentInput = value;
      },
      get isNew() { return editingScriptId === null; },
      get busy() { return scriptBusy; },
      get placeholder() { return SCRIPT_TEMPLATES[scriptTypeInput].template; },
      get namePlaceholder() { return SCRIPT_TEMPLATES[scriptTypeInput].placeholder; },
      save: () => void saveScript(),
      cancel: () => void cancelScript(),
    };
  }

  onDestroy(() => {
    store.expandedScript = null;
  });

  async function saveScript(): Promise<void> {
    let id = (editingScriptId ?? scriptIdInput).trim();
    if (!id || !scriptContentInput.trim() || scriptBusy) return;
    if (!editingScriptId && !id.includes(".")) {
      id = `${id}${SCRIPT_TEMPLATES[scriptTypeInput].ext}`;
    }
    const cat = scriptCategoryInput.trim();
    const content = withScriptCategory(scriptContentInput, cat || null);
    scriptBusy = true;
    const ok = await store.persistScript({ id, content, create: !editingScriptId });
    scriptBusy = false;
    if (ok) {
      if (cat) {
        collapsedScriptFolders = { ...collapsedScriptFolders, [cat]: false };
      }
      closeScriptEditor();
      editingScriptId = null;
      keepDraft();
    }
  }

  const groupedFolders = $derived.by(() => {
    const map = new Map<string, SnippetDto[]>();
    if (!query.trim()) {
      for (const f of customFolders) {
        if (!map.has(f)) map.set(f, []);
      }
    }
    for (const s of filtered) {
      const folder = s.category?.trim() || DEFAULT_FOLDER;
      const list = map.get(folder) ?? [];
      list.push(s);
      map.set(folder, list);
    }
    return Array.from(map.entries())
      .map(([folder, items]) => ({ folder, items }))
      .sort((a, b) => {
        if (a.folder === DEFAULT_FOLDER) return 1;
        if (b.folder === DEFAULT_FOLDER) return -1;
        return a.folder.localeCompare(b.folder);
      });
  });

  function isFolderOpen(folder: string): boolean {
    if (query.trim().length > 0) return true;
    return !collapsedFolders[folder];
  }

  function toggleFolder(folder: string): void {
    collapsedFolders = {
      ...collapsedFolders,
      [folder]: !collapsedFolders[folder],
    };
  }

  async function startNew(prefillFolder = ""): Promise<void> {
    if (snippetUnsaved() && !(await mayLeaveSnippet())) return;
    editingId = null;
    name = "";
    category = prefillFolder;
    creatingInlineFolder = false;
    command = "";
    description = "";
    tagsInput = "";
    confirmBeforeRun = false;
    savedSnippetFields = snippetFields();
    folderEditorOpen = false;
    editorOpen = true;
  }

  async function startEdit(s: SnippetDto): Promise<void> {
    if (snippetUnsaved() && !(await mayLeaveSnippet())) return;
    editingId = s.id;
    name = s.name;
    category = s.category ?? "";
    creatingInlineFolder = false;
    command = s.command;
    description = s.description ?? "";
    tagsInput = s.tags.join(", ");
    confirmBeforeRun = s.confirm_before_run;
    savedSnippetFields = snippetFields();
    folderEditorOpen = false;
    editorOpen = true;
  }

  function createFolder(e: Event): void {
    e.preventDefault();
    const trimmed = newFolderName.trim();
    if (!trimmed) return;
    if (activeTab === "scripts") {
      if (!customScriptFolders.includes(trimmed)) {
        customScriptFolders = [...customScriptFolders, trimmed];
        saveStoredFolders(customScriptFolders, SCRIPT_STORAGE_KEY);
      }
      collapsedScriptFolders = { ...collapsedScriptFolders, [trimmed]: false };
      newFolderName = "";
      folderEditorOpen = false;
      store.showToast(tr("Folder \"{trimmed}\" created", { trimmed }));
      return;
    }
    if (!customFolders.includes(trimmed)) {
      customFolders = [...customFolders, trimmed];
      saveStoredFolders(customFolders);
    }
    collapsedFolders = { ...collapsedFolders, [trimmed]: false };
    newFolderName = "";
    folderEditorOpen = false;
    store.showToast(tr("Folder \"{trimmed}\" created", { trimmed }));
  }

  function openFolderMenu(e: MouseEvent, folder: string): void {
    e.preventDefault();
    e.stopPropagation();
    store.contextMenu = null;
    store.groupContextMenu = null;
    store.tabContextMenu = null;
    const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
    const vh = typeof window !== "undefined" ? window.innerHeight : 800;
    const x = Math.min(Math.max(8, e.clientX), Math.max(8, vw - 180));
    const y = Math.min(Math.max(8, e.clientY), Math.max(8, vh - 96));
    folderMenu = { x, y, folder };
  }

  function startRenameFolder(folder: string): void {
    folderMenu = null;
    renamingFolder = folder;
    renameFolderValue = folder === DEFAULT_FOLDER ? "" : folder;
  }

  /** Moves the items of a folder. The ones that cannot be saved stay in it, and the user is told. */
  async function saveEach<T>(items: T[], save: (item: T) => Promise<boolean>): Promise<boolean> {
    let failed = 0;
    let error = "";
    for (const item of items) {
      if (await save(item)) continue;
      failed += 1;
      error = store.toast?.message ?? "";
    }
    if (failed === 0) return true;
    store.showToast(
      trn(failed, "{n} item was not moved: {error}", "{n} items were not moved: {error}", { error }),
      "error",
    );
    return false;
  }

  async function commitRenameScriptFolder(oldFolder: string, nextName: string): Promise<void> {
    if (customScriptFolders.includes(oldFolder)) {
      customScriptFolders = Array.from(
        new Set(customScriptFolders.map((f) => (f === oldFolder ? nextName : f))),
      );
    } else if (!customScriptFolders.includes(nextName)) {
      customScriptFolders = [...customScriptFolders, nextName];
    }
    saveStoredFolders(customScriptFolders, SCRIPT_STORAGE_KEY);

    const targets = store.scripts.filter(
      (sc) => extractScriptCategory(sc.content) === oldFolder,
    );
    const moved = await saveEach(targets, (sc) =>
      store.persistScript({ id: sc.id, content: withScriptCategory(sc.content, nextName) }),
    );
    collapsedScriptFolders = { ...collapsedScriptFolders, [nextName]: false };
    if (moved) store.showToast(tr("Folder renamed to \"{nextName}\"", { nextName }));
  }

  async function deleteScriptFolder(folder: string): Promise<void> {
    customScriptFolders = customScriptFolders.filter((f) => f !== folder);
    saveStoredFolders(customScriptFolders, SCRIPT_STORAGE_KEY);

    const targets = store.scripts.filter((sc) => extractScriptCategory(sc.content) === folder);
    const moved = await saveEach(targets, (sc) =>
      store.persistScript({ id: sc.id, content: withScriptCategory(sc.content, null) }),
    );
    if (!moved) return;
    store.showToast(
      targets.length > 0
        ? trn(targets.length, "Folder \"{folder}\" deleted ({n} script moved to {general})", "Folder \"{folder}\" deleted ({n} scripts moved to {general})", { folder, general: folderLabel(DEFAULT_FOLDER) })
        : tr("Folder \"{folder}\" deleted", { folder }),
    );
  }

  async function commitRenameFolder(): Promise<void> {
    const oldFolder = renamingFolder;
    const nextName = renameFolderValue.trim();
    renamingFolder = null;
    renameFolderValue = "";
    if (!oldFolder || !nextName || nextName === oldFolder) return;

    if (activeTab === "scripts") {
      await commitRenameScriptFolder(oldFolder, nextName);
      return;
    }

    if (customFolders.includes(oldFolder)) {
      customFolders = Array.from(
        new Set(customFolders.map((f) => (f === oldFolder ? nextName : f))),
      );
      saveStoredFolders(customFolders);
    } else if (!customFolders.includes(nextName)) {
      customFolders = [...customFolders, nextName];
      saveStoredFolders(customFolders);
    }

    const targets = store.snippets.filter(
      (s) => (s.category?.trim() || DEFAULT_FOLDER) === oldFolder,
    );
    const moved = await saveEach(targets, (s) =>
      store.persistSnippet({
        id: s.id,
        name: s.name,
        command: s.command,
        category: nextName,
        description: s.description,
        tags: s.tags,
        confirm_before_run: s.confirm_before_run,
      }),
    );
    collapsedFolders = { ...collapsedFolders, [nextName]: false };
    if (moved) store.showToast(tr("Folder renamed to \"{nextName}\"", { nextName }));
  }

  async function deleteFolder(folder: string): Promise<void> {
    folderMenu = null;
    if (folder === DEFAULT_FOLDER) return;

    if (activeTab === "scripts") {
      await deleteScriptFolder(folder);
      return;
    }

    customFolders = customFolders.filter((f) => f !== folder);
    saveStoredFolders(customFolders);

    const targets = store.snippets.filter((s) => (s.category?.trim() ?? "") === folder);
    const moved = await saveEach(targets, (s) =>
      store.persistSnippet({
        id: s.id,
        name: s.name,
        command: s.command,
        category: null,
        description: s.description,
        tags: s.tags,
        confirm_before_run: s.confirm_before_run,
      }),
    );
    if (!moved) return;
    store.showToast(
      targets.length > 0
        ? trn(targets.length, "Folder \"{folder}\" deleted ({n} snippet moved to {general})", "Folder \"{folder}\" deleted ({n} snippets moved to {general})", { folder, general: folderLabel(DEFAULT_FOLDER) })
        : tr("Folder \"{folder}\" deleted", { folder }),
    );
  }

  async function save(e: Event): Promise<void> {
    e.preventDefault();
    if (!name.trim() || !command.trim() || busy) return;
    busy = true;
    const folderVal = category.trim() || null;
    const ok = await store.persistSnippet({
      id: editingId,
      name: name.trim(),
      command: command.trim(),
      category: folderVal,
      description: description.trim() || null,
      tags: tagsInput.split(",").map((t) => t.trim()).filter(Boolean),
      confirm_before_run: confirmBeforeRun,
    });
    busy = false;
    if (ok) {
      if (folderVal) {
        collapsedFolders = { ...collapsedFolders, [folderVal]: false };
      }
      editorOpen = false;
      creatingInlineFolder = false;
      keepDraft();
    }
  }
</script>

<svelte:window
  onclick={() => {
    if (folderMenu) folderMenu = null;
  }}
  onkeydown={(e) => {
    if (e.key === "Escape") {
      if (folderMenu) folderMenu = null;
      if (renamingFolder) renamingFolder = null;
    }
  }}
/>

<div class="panel">
  <div class="panel-header">
    <span class="panel-title">{tr("Snippets & Scripts")}</span>
    <div class="header-actions">
      {#if activeTab === "scripts"}
        <button
          type="button"
          class="hdr-btn"
          onclick={() => startNewScript()}
          title={tr("New Script")}
        >
          <svg viewBox="0 0 16 16" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.8">
            <path d="M8 3.2v9.6M3.2 8h9.6" stroke-linecap="round" />
          </svg>
          <span>{tr("Script")}</span>
        </button>
        <button
          type="button"
          class={["hdr-btn", folderEditorOpen && "active"]}
          onclick={() => {
            folderEditorOpen = !folderEditorOpen;
          }}
          title={tr("New Folder")}
        >
          <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round">
            <path d="M2 4.3A1.2 1.2 0 0 1 3.2 3.1h3l1.3 1.3h5.3A1.2 1.2 0 0 1 14 5.6v6.2a1.2 1.2 0 0 1-1.2 1.2H3.2A1.2 1.2 0 0 1 2 11.8V4.3Z" />
          </svg>
          <span>{tr("Folder")}</span>
        </button>
      {:else}
        <button
          type="button"
          class="hdr-btn"
          onclick={() => startNew()}
          title={tr("New Snippet")}
        >
          <svg viewBox="0 0 16 16" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.8">
            <path d="M8 3.2v9.6M3.2 8h9.6" stroke-linecap="round" />
          </svg>
          <span>{tr("Snippet")}</span>
        </button>
        <button
          type="button"
          class={["hdr-btn", folderEditorOpen && "active"]}
          onclick={() => {
            folderEditorOpen = !folderEditorOpen;
          }}
          title={tr("New Folder")}
        >
          <svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round">
            <path d="M2 4.3A1.2 1.2 0 0 1 3.2 3.1h3l1.3 1.3h5.3A1.2 1.2 0 0 1 14 5.6v6.2a1.2 1.2 0 0 1-1.2 1.2H3.2A1.2 1.2 0 0 1 2 11.8V4.3Z" />
          </svg>
          <span>{tr("Folder")}</span>
        </button>
      {/if}
    </div>
  </div>

  <div class="tab-switch" role="tablist" aria-label={tr("Library view")}>
    <button
      type="button"
      role="tab"
      aria-selected={activeTab === "snippets"}
      class={["tab-pill", activeTab === "snippets" && "active"]}
      onclick={() => {
        activeTab = "snippets";
        folderEditorOpen = false;
        renamingFolder = null;
      }}
    >
      {tr("Snippets")} <span class="tab-cnt">{store.snippets.length}</span>
    </button>
    <button
      type="button"
      role="tab"
      aria-selected={activeTab === "scripts"}
      class={["tab-pill", activeTab === "scripts" && "active"]}
      onclick={() => {
        activeTab = "scripts";
        folderEditorOpen = false;
        renamingFolder = null;
        void store.loadScripts();
      }}
    >
      {tr("Scripts")} <span class="tab-cnt">{store.scripts.length}</span>
    </button>
  </div>

  <div class="search-wrap">
    <div class="search-box">
      <input
        type="text"
        placeholder={activeTab === "scripts" ? tr("Filter scripts...") : tr("Filter snippets...")}
        bind:value={query}
      />
      {#if query}
        <button type="button" class="clear-x" aria-label={tr("Clear filter")} onclick={() => (query = "")}>
          ×
        </button>
      {:else}
        <svg class="search-ico" viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.5">
          <circle cx="7.2" cy="7.2" r="4.6" />
          <path d="M10.8 10.8 14 14" stroke-linecap="round" />
        </svg>
      {/if}
    </div>
  </div>

  {#if folderEditorOpen}
    <form class="editor folder-form" onsubmit={createFolder}>
      <span class="field-lbl">{tr("New Folder Name")}</span>
      <input
        type="text"
        placeholder={tr("e.g. Docker & Containers")}
        bind:value={newFolderName}
        required
      />
      <div class="editor-actions">
        <button type="button" class="btn-ghost" onclick={() => (folderEditorOpen = false)}>
          {tr("Cancel")}
        </button>
        <button type="submit" class="btn-primary">{tr("Create")}</button>
      </div>
    </form>
  {/if}

  {#if editorOpen && activeTab === "snippets"}
    <form class="editor" onsubmit={save}>
      <input type="text" placeholder={tr("Snippet name")} bind:value={name} required />

      <span class="field-lbl">{tr("Folder / Category")}</span>
      {#if creatingInlineFolder}
        <div class="inline-folder-row">
          <input
            type="text"
            placeholder={tr("New folder name…")}
            bind:value={category}
          />
          <button
            type="button"
            class="btn-ghost sm"
            onclick={() => (creatingInlineFolder = false)}
          >
            {tr("List")}
          </button>
        </div>
      {:else}
        <div class="folder-select-wrap">
          <svg class="sel-ico" viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round">
            <path d="M2 4.3A1.2 1.2 0 0 1 3.2 3.1h3l1.3 1.3h5.3A1.2 1.2 0 0 1 14 5.6v6.2a1.2 1.2 0 0 1-1.2 1.2H3.2A1.2 1.2 0 0 1 2 11.8V4.3Z" />
          </svg>
          <select
            class="folder-select"
            value={category}
            onchange={(e) => {
              const v = e.currentTarget.value;
              if (v === "__new__") {
                category = "";
                creatingInlineFolder = true;
              } else {
                category = v;
              }
            }}
          >
            <option value="">{tr("Select or create folder...")}</option>
            {#each allFolders as f (f)}
              <option value={f}>{f}</option>
            {/each}
            <option value="__new__">{tr("+ Create new folder…")}</option>
          </select>
        </div>
      {/if}

      <textarea
        rows="3"
        placeholder={tr("Command to send (e.g. docker ps -a)")}
        bind:value={command}
        required
      ></textarea>
      <input type="text" placeholder={tr("Description (optional)")} bind:value={description} />
      <input type="text" placeholder={tr("Tags, separated by commas (optional)")} bind:value={tagsInput} />
      <label class="confirm-lbl">
        <input type="checkbox" bind:checked={confirmBeforeRun} />
        {tr("Ask before running")}
      </label>
      <div class="editor-actions">
        <button type="button" class="btn-ghost" onclick={cancelSnippet}>{tr("Cancel")}</button>
        <button type="submit" class="btn-primary" disabled={busy}>
          {editingId ? tr("Update") : tr("Save")}
        </button>
      </div>
    </form>
  {/if}

  {#if activeTab === "scripts"}
    {#if scriptEditorOpen}
      <form class="editor" onsubmit={(e) => {
          e.preventDefault();
          void saveScript();
        }}
      >
        {#if !editingScriptId}
          <span class="field-lbl">{tr("Type")}</span>
          <div class="script-type-row" role="radiogroup" aria-label={tr("Script type")}>
            {#each (["bash", "python", "ansible"] as const) as t (t)}
              <button
                type="button"
                role="radio"
                aria-checked={scriptTypeInput === t}
                class={["script-type-pill", scriptTypeInput === t && "active"]}
                onclick={() => selectScriptType(t)}
              >
                {SCRIPT_TEMPLATES[t].label}
              </button>
            {/each}
          </div>
        {/if}
        <span class="field-lbl">{tr("Script Name")}</span>
        <input
          type="text"
          placeholder={SCRIPT_TEMPLATES[scriptTypeInput].placeholder}
          bind:value={scriptIdInput}
          disabled={editingScriptId !== null}
          required
        />
        <span class="field-lbl">{tr("Folder / Category (optional)")}</span>
        <input
          type="text"
          placeholder={tr("e.g. Backups & Maintenance")}
          list="nook-script-folders"
          bind:value={scriptCategoryInput}
        />
        <datalist id="nook-script-folders">
          {#each allScriptFolders as f (f)}
            <option value={f}></option>
          {/each}
        </datalist>
        <div class="source-head">
          <span class="field-lbl">{tr("Script Source")}</span>
          <button
            type="button"
            class="mini-btn"
            title={tr("Expand editor")}
            aria-label={tr("Expand editor")}
            onclick={expandScript}
          >
            <svg viewBox="0 0 16 16" width="12.5" height="12.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
              <path d="M9.6 2.8h3.6v3.6M13.2 2.8 9.4 6.6M6.4 13.2H2.8V9.6M2.8 13.2l3.8-3.8" />
            </svg>
          </button>
        </div>
        <textarea
          rows="7"
          placeholder={SCRIPT_TEMPLATES[scriptTypeInput].template}
          bind:value={scriptContentInput}
          required
        ></textarea>
        <div class="editor-actions">
          <button type="button" class="btn-ghost" onclick={cancelScript}>
            {tr("Cancel")}
          </button>
          <button type="submit" class="btn-primary" disabled={scriptBusy}>
            {editingScriptId ? tr("Update") : tr("Save")}
          </button>
        </div>
      </form>
    {/if}

    <div class="list">
      {#if groupedScriptFolders.length === 0}
        <div class="empty">
          {#if query}
            {tr("No matching scripts.")}
          {:else}
            {#each rich("No saved scripts yet. Click <1>+ Script</1> to create Bash (<2>.sh</2>), Python (<3>.py</3>), or Ansible (<4>.yml</4>) scripts.") as part}{#if part.tag === 1}<strong>{part.text}</strong>{:else if part.tag === 2}<code>{part.text}</code>{:else if part.tag === 3}<code>{part.text}</code>{:else if part.tag === 4}<code>{part.text}</code>{:else}{part.text}{/if}{/each}
          {/if}
        </div>
      {:else}
        {#each groupedScriptFolders as group (group.folder)}
          <div class="folder-block">
            {#if renamingFolder === group.folder}
              <form
                class="folder-rename-row"
                onsubmit={(e) => {
                  e.preventDefault();
                  void commitRenameFolder();
                }}
              >
                <svg class="folder-ico" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round">
                  <path d="M2 4.2A1.2 1.2 0 0 1 3.2 3h3.2l1.4 1.5h5A1.2 1.2 0 0 1 14 5.7v6.1a1.2 1.2 0 0 1-1.2 1.2H3.2A1.2 1.2 0 0 1 2 11.8V4.2Z" />
                </svg>
                <input
                  type="text"
                  class="folder-rename-input"
                  placeholder={tr("Folder name…")}
                  bind:value={renameFolderValue}
                  onblur={() => void commitRenameFolder()}
                  onkeydown={(e) => {
                    if (e.key === "Escape") {
                      e.stopPropagation();
                      renamingFolder = null;
                    }
                  }}
                />
              </form>
            {:else}
              <button
                type="button"
                class="folder-row"
                aria-expanded={isScriptFolderOpen(group.folder)}
                onclick={() => toggleScriptFolder(group.folder)}
                oncontextmenu={(e) => openFolderMenu(e, group.folder)}
              >
                <svg class={["chev", isScriptFolderOpen(group.folder) && "open"]} viewBox="0 0 12 12" width="10" height="10" fill="none" stroke="currentColor" stroke-width="1.6">
                  <path d="M4.2 2.8 7.8 6l-3.6 3.2" stroke-linecap="round" stroke-linejoin="round" />
                </svg>
                <svg class="folder-ico" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round">
                  <path d="M2 4.2A1.2 1.2 0 0 1 3.2 3h3.2l1.4 1.5h5A1.2 1.2 0 0 1 14 5.7v6.1a1.2 1.2 0 0 1-1.2 1.2H3.2A1.2 1.2 0 0 1 2 11.8V4.2Z" />
                </svg>
                <span class="folder-name">{folderLabel(group.folder)}</span>
                <span class="folder-count">{group.items.length}</span>
              </button>
            {/if}

            {#if isScriptFolderOpen(group.folder)}
              <div class="folder-children">
                {#if group.items.length === 0}
                  <button
                    type="button"
                    class="empty-folder-add"
                    onclick={() => startNewScript(group.folder)}
                  >
                    {tr("+ Add script to {folder}", { folder: folderLabel(group.folder) })}
                  </button>
                {:else}
                  {#each group.items as sc (sc.id)}
                    <div class="snippet-card">
                      <div class="snippet-top">
                        <span class="snippet-name">{sc.id}</span>
                        <div class="snippet-btns">
                          <button
                            type="button"
                            class="mini-btn run"
                            title={sc.kind === "ansible"
                              ? tr("Run Ansible playbook in Local Shell")
                              : tr("Run script in active terminal")}
                            aria-label={tr("Run {id}", { id: sc.id })}
                            onclick={() => void store.runScriptInActiveTerminal(sc)}
                          >
                            <svg viewBox="0 0 16 16" width="12" height="12" fill="currentColor">
                              <path d="M4.5 3.1 12.6 8l-8.1 4.9V3.1Z" />
                            </svg>
                          </button>
                          <button
                            type="button"
                            class="mini-btn"
                            title={tr("Edit script")}
                            aria-label={tr("Edit {id}", { id: sc.id })}
                            onclick={() => startEditScript(sc)}
                          >
                            <svg viewBox="0 0 16 16" width="12.5" height="12.5" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round">
                              <path d="M11.2 2.6a1.6 1.6 0 0 1 2.2 2.2L5.6 12.6l-3 .8.8-3 7.8-7.8Z" />
                            </svg>
                          </button>
                          <button
                            type="button"
                            class="mini-btn danger"
                            title={tr("Delete script")}
                            aria-label={tr("Delete {id}", { id: sc.id })}
                            onclick={() => void store.removeScript(sc.id)}
                          >
                            <svg viewBox="0 0 16 16" width="12.5" height="12.5" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round">
                              <path d="M3 4.5h10M6 4.5V3.1a.8.8 0 0 1 .8-.8h2.4a.8.8 0 0 1 .8.8v1.4M4.3 4.5l.6 8.3a1.2 1.2 0 0 0 1.2 1.1h3.8a1.2 1.2 0 0 0 1.2-1.1l.6-8.3" />
                            </svg>
                          </button>
                        </div>
                      </div>
                      <p class="snippet-desc">{scriptKindLabel(sc)} · {formatBytes(sc.content)}</p>
                    </div>
                  {/each}
                {/if}
              </div>
            {/if}
          </div>
        {/each}
      {/if}
    </div>
  {:else}
  <div class="list">
    {#if groupedFolders.length === 0}
      <div class="empty">
        {#if query}
          {tr("No matching snippets.")}
        {:else}
          {#each rich("No saved snippets yet. Click <1>+ Snippet</1> to create reusable commands for your terminals.") as part}{#if part.tag === 1}<strong>{part.text}</strong>{:else}{part.text}{/if}{/each}
        {/if}
      </div>
    {:else}
      {#each groupedFolders as group (group.folder)}
        <div class="folder-block">
          {#if renamingFolder === group.folder}
            <form
              class="folder-rename-row"
              onsubmit={(e) => {
                e.preventDefault();
                void commitRenameFolder();
              }}
            >
              <svg class="folder-ico" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round">
                <path d="M2 4.2A1.2 1.2 0 0 1 3.2 3h3.2l1.4 1.5h5A1.2 1.2 0 0 1 14 5.7v6.1a1.2 1.2 0 0 1-1.2 1.2H3.2A1.2 1.2 0 0 1 2 11.8V4.2Z" />
              </svg>
              <input
                type="text"
                class="folder-rename-input"
                placeholder={tr("Folder name…")}
                bind:value={renameFolderValue}
                onblur={() => void commitRenameFolder()}
                onkeydown={(e) => {
                  if (e.key === "Escape") {
                    e.stopPropagation();
                    renamingFolder = null;
                  }
                }}
              />
            </form>
          {:else}
            <button
              type="button"
              class="folder-row"
              onclick={() => toggleFolder(group.folder)}
              oncontextmenu={(e) => openFolderMenu(e, group.folder)}
            >
              <svg class={["chev", isFolderOpen(group.folder) && "open"]} viewBox="0 0 12 12" width="10" height="10" fill="none" stroke="currentColor" stroke-width="1.6">
                <path d="M4.2 2.8 7.8 6l-3.6 3.2" stroke-linecap="round" stroke-linejoin="round" />
              </svg>
              <svg class="folder-ico" viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round">
                <path d="M2 4.2A1.2 1.2 0 0 1 3.2 3h3.2l1.4 1.5h5A1.2 1.2 0 0 1 14 5.7v6.1a1.2 1.2 0 0 1-1.2 1.2H3.2A1.2 1.2 0 0 1 2 11.8V4.2Z" />
              </svg>
              <span class="folder-name">{folderLabel(group.folder)}</span>
              <span class="folder-count">{group.items.length}</span>
            </button>
          {/if}

          {#if isFolderOpen(group.folder)}
            <div class="folder-children">
              {#if group.items.length === 0}
                <button
                  type="button"
                  class="empty-folder-add"
                  onclick={() => startNew(group.folder)}
                >
                  {tr("+ Add snippet to {folder}", { folder: folderLabel(group.folder) })}
                </button>
              {:else}
                {#each group.items as s (s.id)}
                  <div class="snippet-card">
                    <div class="snippet-top">
                      <span class="snippet-name">{s.name}</span>
                      <div class="snippet-btns">
                        <button
                          type="button"
                          class="mini-btn run"
                          title={tr("Run in active terminal (sends Enter)")}
                          aria-label={tr("Run {name}", { name: s.name })}
                          onclick={() => void store.runSnippetInActiveTerminal(s, true)}
                        >
                          <svg viewBox="0 0 16 16" width="12" height="12" fill="currentColor">
                            <path d="M4.5 3.1 12.6 8l-8.1 4.9V3.1Z" />
                          </svg>
                        </button>
                        <button
                          type="button"
                          class="mini-btn"
                          title={tr("Paste into active terminal (no Enter)")}
                          aria-label={tr("Paste {name}", { name: s.name })}
                          onclick={() => void store.runSnippetInActiveTerminal(s, false)}
                        >
                          <svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round">
                            <rect x="2" y="2.8" width="9.5" height="8.2" rx="1.3" />
                            <path d="m4.5 5.6 1.8 1.4-1.8 1.4M7.5 8.4h2" />
                            <rect x="8.8" y="8.6" width="5.2" height="5" rx="0.9" fill="var(--bg-surface)" />
                          </svg>
                        </button>
                        <button
                          type="button"
                          class="mini-btn"
                          title={tr("Edit snippet")}
                          aria-label={tr("Edit {name}", { name: s.name })}
                          onclick={() => startEdit(s)}
                        >
                          <svg viewBox="0 0 16 16" width="12.5" height="12.5" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round">
                            <path d="M11.2 2.6a1.6 1.6 0 0 1 2.2 2.2L5.6 12.6l-3 .8.8-3 7.8-7.8Z" />
                          </svg>
                        </button>
                        <button
                          type="button"
                          class="mini-btn danger"
                          title={tr("Delete snippet")}
                          aria-label={tr("Delete {name}", { name: s.name })}
                          onclick={() => void store.removeSnippet(s.id)}
                        >
                          <svg viewBox="0 0 16 16" width="12.5" height="12.5" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round">
                            <path d="M3 4.5h10M6 4.5V3.1a.8.8 0 0 1 .8-.8h2.4a.8.8 0 0 1 .8.8v1.4M4.3 4.5l.6 8.3a1.2 1.2 0 0 0 1.2 1.1h3.8a1.2 1.2 0 0 0 1.2-1.1l.6-8.3" />
                          </svg>
                        </button>
                      </div>
                    </div>
                    <code class="snippet-cmd">{s.command}</code>
                    {#if s.description}
                      <p class="snippet-desc">{s.description}</p>
                    {/if}
                  </div>
                {/each}
              {/if}
            </div>
          {/if}
        </div>
      {/each}
    {/if}
  </div>
  {/if}

  {#if folderMenu}
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="folder-ctx-menu"
      style="left: {folderMenu.x}px; top: {folderMenu.y}px"
      onclick={(e) => e.stopPropagation()}
      oncontextmenu={(e) => e.preventDefault()}
    >
      <button
        type="button"
        class="ctx-item"
        onclick={() => {
          if (folderMenu) startRenameFolder(folderMenu.folder);
        }}
      >
        <svg class="ctx-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
          <path d="M5.5 3h5M5.5 13h5M8 3v10" stroke-linecap="round" />
        </svg>
        <span class="ctx-lbl">{tr("Rename…")}</span>
      </button>

      <div class="ctx-sep"></div>

      <button
        type="button"
        class="ctx-item danger"
        disabled={folderMenu.folder === DEFAULT_FOLDER}
        onclick={() => {
          if (folderMenu) void deleteFolder(folderMenu.folder);
        }}
      >
        <svg class="ctx-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round">
          <path d="M3 4.5h10M6 4.5V3.1a.8.8 0 0 1 .8-.8h2.4a.8.8 0 0 1 .8.8v1.4M4.3 4.5l.6 8.3a1.2 1.2 0 0 0 1.2 1.1h3.8a1.2 1.2 0 0 0 1.2-1.1l.6-8.3" />
        </svg>
        <span class="ctx-lbl">{tr("Delete")}</span>
      </button>
    </div>
  {/if}
</div>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
  }

  .panel-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    padding: 10px 10px 6px;
  }

  .panel-title {
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .tab-switch {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 2px;
    margin: 0 10px 8px;
    padding: 3px;
    border-radius: 8px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
  }

  .tab-pill {
    height: 26px;
    border-radius: 6px;
    background: transparent;
    border: 1px solid transparent;
    color: var(--text-muted);
    font-size: 11.8px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
  }

  .tab-pill:hover {
    color: var(--text-primary);
  }

  .tab-pill.active {
    background: var(--bg-elevated);
    border-color: var(--border-strong);
    color: var(--text-primary);
    font-weight: 600;
  }

  .tab-cnt {
    font-size: 10px;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 5px;
    background: color-mix(in srgb, var(--text-primary) 8%, transparent);
    color: var(--text-muted);
  }

  .tab-pill.active .tab-cnt {
    background: color-mix(in srgb, var(--text-primary) 16%, transparent);
    color: var(--text-primary);
  }

  .header-actions {
    display: flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
  }

  .hdr-btn {
    height: 25px;
    padding: 0 8px;
    border-radius: 6px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .hdr-btn:hover,
  .hdr-btn.active {
    background: var(--bg-elevated);
    border-color: var(--border-strong);
  }

  .search-wrap {
    padding: 4px 10px 8px;
  }

  .search-box {
    display: flex;
    align-items: center;
    height: 30px;
    padding: 0 9px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    gap: 6px;
  }

  .search-box:focus-within {
    border-color: var(--border-strong);
  }

  .search-box input {
    flex: 1;
    min-width: 0;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-size: 12.2px;
  }

  .search-ico,
  .clear-x {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .clear-x {
    font-size: 15px;
    line-height: 1;
  }

  .clear-x:hover {
    color: var(--text-primary);
  }

  .editor {
    margin: 0 10px 10px;
    padding: 10px;
    border-radius: 9px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .field-lbl {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-secondary);
    margin-top: 1px;
  }

  .source-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .editor input,
  .editor textarea {
    width: 100%;
    padding: 6px 9px;
    border-radius: 6px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 12px;
    outline: none;
    resize: vertical;
  }

  .editor textarea {
    font-family: var(--font-mono);
  }

  .editor input:focus,
  .editor textarea:focus {
    border-color: var(--accent-blue);
  }

  .folder-select-wrap {
    position: relative;
    display: flex;
    align-items: center;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    border-radius: 6px;
    padding-left: 8px;
  }

  .folder-select-wrap:focus-within {
    border-color: var(--accent-blue);
  }

  .sel-ico {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .folder-select {
    flex: 1;
    min-width: 0;
    height: 30px;
    padding: 0 8px;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-size: 12px;
    cursor: pointer;
  }

  .inline-folder-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .editor .confirm-lbl {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .editor .confirm-lbl input {
    width: auto;
    height: auto;
  }

  .editor-actions {
    display: flex;
    justify-content: flex-end;
    gap: 7px;
    margin-top: 2px;
  }

  .btn-ghost {
    padding: 5px 10px;
    border-radius: 6px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .btn-ghost.sm {
    padding: 5px 8px;
    font-size: 11.5px;
    flex-shrink: 0;
  }

  .btn-ghost:hover {
    background: var(--bg-elevated);
    color: var(--text-primary);
  }

  .btn-primary {
    padding: 5px 12px;
    border-radius: 6px;
    background: var(--accent-blue);
    color: #fff;
    font-size: 12px;
    font-weight: 500;
  }

  .btn-primary:hover:not(:disabled) {
    background: var(--accent-blue-hover);
  }

  .script-type-row {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 5px;
  }

  .script-type-pill {
    height: 26px;
    border-radius: 6px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 500;
  }

  .script-type-pill:hover {
    border-color: var(--border-strong);
    color: var(--text-primary);
  }

  .script-type-pill.active {
    background: color-mix(in srgb, var(--accent-blue) 22%, transparent);
    border-color: var(--accent-blue);
    color: #fff;
  }

  .list {
    flex: 1;
    overflow-y: auto;
    padding: 2px 8px 12px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .empty {
    padding: 22px 12px;
    text-align: center;
    color: var(--text-muted);
    font-size: 12px;
    line-height: 1.5;
  }

  .folder-block {
    display: flex;
    flex-direction: column;
  }

  .folder-row {
    width: 100%;
    height: 30px;
    padding: 0 6px;
    border-radius: 6px;
    display: flex;
    align-items: center;
    gap: 7px;
    color: var(--text-primary);
    text-align: left;
  }

  .folder-row:hover {
    background: var(--bg-hover);
  }

  .chev {
    color: var(--text-muted);
    transition: transform 140ms ease;
    flex-shrink: 0;
  }

  .chev.open {
    transform: rotate(90deg);
  }

  .folder-ico {
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .folder-name {
    flex: 1;
    min-width: 0;
    font-size: 12.6px;
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .folder-count {
    min-width: 19px;
    height: 18px;
    padding: 0 6px;
    border-radius: 999px;
    background: color-mix(in srgb, var(--text-primary) 6%, transparent);
    color: var(--text-muted);
    font-size: 11px;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .folder-children {
    margin: 4px 0 6px 10px;
    padding-left: 11px;
    border-left: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .empty-folder-add {
    width: 100%;
    padding: 8px 10px;
    border-radius: 7px;
    border: 1px dashed var(--border-subtle);
    color: var(--text-muted);
    font-size: 11.5px;
    text-align: left;
  }

  .empty-folder-add:hover {
    border-color: var(--border-strong);
    color: var(--text-primary);
    background: var(--bg-surface);
  }

  .snippet-card {
    padding: 9px 10px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .snippet-card:hover {
    border-color: var(--border-strong);
  }

  .snippet-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .snippet-name {
    font-size: 12.6px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }

  .snippet-btns {
    display: flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
  }

  .mini-btn {
    width: 22px;
    height: 22px;
    border-radius: 5px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
  }

  .mini-btn:hover {
    background: var(--bg-elevated);
    color: var(--text-primary);
  }

  .mini-btn.run:hover {
    background: rgba(56, 211, 153, 0.16);
    color: var(--status-green);
  }

  .mini-btn.danger:hover {
    background: rgba(241, 92, 92, 0.16);
    color: var(--status-red);
  }

  .snippet-cmd {
    display: block;
    font-family: var(--font-mono);
    font-size: 11.8px;
    color: var(--text-primary);
    background: var(--bg-app);
    border: 1px solid color-mix(in srgb, var(--text-primary) 4%, transparent);
    padding: 6px 8px;
    border-radius: 6px;
    white-space: pre-wrap;
    word-break: break-all;
  }

  .snippet-desc {
    margin: 0;
    font-size: 11px;
    color: var(--text-muted);
  }

  .folder-rename-row {
    display: flex;
    align-items: center;
    gap: 7px;
    height: 30px;
    padding: 0 6px;
  }

  .folder-rename-input {
    flex: 1;
    min-width: 0;
    height: 24px;
    padding: 0 7px;
    border-radius: 5px;
    background: var(--bg-app);
    border: 1px solid var(--accent-blue);
    color: var(--text-primary);
    font-size: 12.2px;
    outline: none;
  }

  .folder-ctx-menu {
    position: fixed;
    z-index: 95;
    min-width: 168px;
    padding: 5px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow:
      0 18px 42px rgba(0, 0, 0, 0.55),
      0 2px 8px rgba(0, 0, 0, 0.35);
    display: flex;
    flex-direction: column;
    gap: 1px;
    backdrop-filter: blur(14px);
  }

  .ctx-item {
    width: 100%;
    height: 29px;
    padding: 0 9px;
    border-radius: 6px;
    display: flex;
    align-items: center;
    gap: 9px;
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 450;
    text-align: left;
  }

  .ctx-item:hover:not(:disabled) {
    background: var(--bg-active-row);
  }

  .ctx-item:disabled {
    opacity: 0.38;
    cursor: not-allowed;
  }

  .ctx-ico {
    width: 14px;
    height: 14px;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .ctx-lbl {
    flex: 1;
  }

  .ctx-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 4px 6px;
  }

  .ctx-item.danger {
    color: var(--status-red);
  }

  .ctx-item.danger .ctx-ico {
    color: var(--status-red);
  }

  .ctx-item.danger:hover:not(:disabled) {
    background: rgba(241, 92, 92, 0.14);
  }
</style>
