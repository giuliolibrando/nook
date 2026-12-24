<script lang="ts">
  import { tr, trn } from "../lib/i18n.svelte";
  import { onDestroy, onMount } from "svelte";
  import {
    sftpCancelTransfer,
    sftpChmodLocal,
    sftpChmodRemote,
    sftpClose,
    sftpDeleteLocal,
    sftpDeleteRemote,
    sftpListLocal,
    sftpListRemote,
    sftpMkdirLocal,
    sftpMkdirRemote,
    sftpOpenLocal,
    sftpOpenRemote,
    sftpReadLocalFile,
    sftpReadRemoteFile,
    sftpRenameLocal,
    sftpRenameRemote,
    sftpTransfer,
    sftpWriteLocalFile,
    sftpWriteRemoteFile,
  } from "../lib/api";
  import { dialogs } from "../lib/dialogs.svelte";
  import { copyDropped, entriesOfDrop, hasFiles, type Dropped } from "../lib/droppedFiles";
  import { NO_SELECTION, selectionAfterClick, type PaneSelection } from "../lib/sftpSelection";
  import { store } from "../lib/stores.svelte";
  import type {
    AppTab,
    DirListingDto,
    FileEntryDto,
    SftpDirection,
    SftpTransferProgressDto,
    SftpTransferResultDto,
  } from "../lib/types";
  import SftpOverlays, {
    describeEntries,
    symbolicToOctal,
    type SftpChmodState,
    type SftpEditorState,
    type SftpPromptState,
    type SftpPropertiesState,
  } from "./sftp/SftpOverlays.svelte";

  type PaneSide = "local" | "remote";
  type SortCol = "name" | "size" | "modified";

  const MAX_LISTED_CONFLICTS = 12;

  interface ContextMenuState {
    x: number;
    y: number;
    side: PaneSide;
    entry: FileEntryDto | null;
  }

  interface RunningTransfer {
    id: string;
    direction: SftpDirection;
    label: string;
    /** Missing until the files to copy are known. */
    progress: SftpTransferProgressDto | null;
    cancelling: boolean;
  }

  let {
    tab,
    visible,
  }: {
    tab: AppTab;
    visible: boolean;
  } = $props();

  const conn = $derived(
    tab.connectionId ? store.connections.find((c) => c.id === tab.connectionId) ?? null : null,
  );

  const sftpUri = $derived.by(() => {
    if (conn) {
      const user = conn.username?.trim();
      const hostPart = user ? `${user}@${conn.host}` : conn.host;
      return `sftp://${hostPart}:${conn.port}`;
    }
    return tab.commandPreview ?? "";
  });

  const canOpenSshTerminal = $derived(
    conn !== null && ["ssh", "sftp", "mosh"].includes(conn.protocol.toLowerCase()),
  );

  /** Names this browser to the backend, which keeps one connection for it. */
  const browserId = crypto.randomUUID();
  const remote = $derived(
    tab.connectionId ? { browserId, connectionId: tab.connectionId } : null,
  );

  let rootEl = $state<HTMLDivElement | null>(null);
  /** Whether the last click was in this browser: more than one can be on screen. */
  let hasFocus = false;
  let transfer = $state<RunningTransfer | null>(null);

  let showHidden = $state(false);
  let transferBusy = $state(false);
  let transferNote = $state<string | null>(null);

  // Local pane state
  let localListing = $state<DirListingDto | null>(null);
  let localPathInput = $state("");
  let localFilter = $state("");
  let localLoading = $state(false);
  let localError = $state<string | null>(null);
  let localSort = $state<{ col: SortCol; asc: boolean }>({ col: "name", asc: true });

  // Remote pane state
  let remoteListing = $state<DirListingDto | null>(null);
  let remotePathInput = $state("");
  let remoteFilter = $state("");
  let remoteLoading = $state(false);
  let remoteError = $state<string | null>(null);
  let remoteSort = $state<{ col: SortCol; asc: boolean }>({ col: "name", asc: true });

  // Only one pane has a selection at a time
  let selectedSide = $state<PaneSide>("local");
  let selection = $state<PaneSelection>(NO_SELECTION);

  // Drag & drop between panes
  let dragSource = $state<{ side: PaneSide; entries: FileEntryDto[] } | null>(null);
  let dragOverSide = $state<PaneSide | null>(null);

  // Floating context menu
  let ctxMenu = $state<ContextMenuState | null>(null);
  const ctxEntry = $derived(ctxMenu?.entry ?? null);
  const ctxSide = $derived<PaneSide>(ctxMenu?.side ?? "local");

  // Overlay modals
  let promptState = $state<SftpPromptState | null>(null);
  let editorState = $state<SftpEditorState | null>(null);
  let chmodState = $state<SftpChmodState | null>(null);
  let propertiesState = $state<SftpPropertiesState | null>(null);

  function filterAndSort(
    entries: FileEntryDto[],
    query: string,
    sort: { col: SortCol; asc: boolean },
  ): FileEntryDto[] {
    const q = query.trim().toLowerCase();
    const filtered = entries.filter((e) => {
      if (!showHidden && e.name.startsWith(".")) return false;
      if (q && !e.name.toLowerCase().includes(q)) return false;
      return true;
    });
    const dir = sort.asc ? 1 : -1;
    return filtered.sort((a, b) => {
      if (a.is_dir !== b.is_dir) return a.is_dir ? -1 : 1;
      if (sort.col === "size") return (a.size - b.size) * dir;
      if (sort.col === "modified") {
        const diff = (a.modified_ts ?? 0) - (b.modified_ts ?? 0);
        if (diff !== 0) return diff * dir;
        return a.modified.localeCompare(b.modified) * dir;
      }
      return a.name.toLowerCase().localeCompare(b.name.toLowerCase()) * dir;
    });
  }

  const visibleLocalEntries = $derived(
    filterAndSort(localListing?.entries ?? [], localFilter, localSort),
  );

  const visibleRemoteEntries = $derived(
    filterAndSort(remoteListing?.entries ?? [], remoteFilter, remoteSort),
  );

  /** What is selected and on screen: a row hidden by the filter is not acted on. */
  const selectedEntries = $derived(
    (selectedSide === "local" ? visibleLocalEntries : visibleRemoteEntries).filter((e) =>
      selection.paths.includes(e.path),
    ),
  );
  const singleSelected = $derived(selectedEntries.length === 1);
  /** Follows the verb of the actions that take the whole selection. */
  const ctxCount = $derived(
    selectedEntries.length > 1 ? selectedEntries.length : 0,
  );

  function isSelected(side: PaneSide, entry: FileEntryDto): boolean {
    return selectedSide === side && selection.paths.includes(entry.path);
  }

  function selectOnly(side: PaneSide, entry: FileEntryDto): void {
    selectedSide = side;
    selection = { paths: [entry.path], anchor: entry.path };
  }

  function handleRowClick(e: MouseEvent, side: PaneSide, entry: FileEntryDto): void {
    const shown = side === "local" ? visibleLocalEntries : visibleRemoteEntries;
    selection = selectionAfterClick(
      selectedSide === side ? selection : NO_SELECTION,
      shown.map((row) => row.path),
      entry.path,
      { toggle: e.metaKey || e.ctrlKey, range: e.shiftKey },
    );
    selectedSide = side;
  }

  function forgetMissing(side: PaneSide, listing: DirListingDto): void {
    if (selectedSide !== side) return;
    const paths = selection.paths.filter((p) => listing.entries.some((e) => e.path === p));
    selection = { ...selection, paths };
  }

  function startRowDrag(side: PaneSide, entry: FileEntryDto): void {
    if (!isSelected(side, entry)) selectOnly(side, entry);
    dragSource = { side, entries: selectedEntries };
  }

  const clampedCtxPos = $derived.by(() => {
    if (!ctxMenu) return { left: 0, top: 0 };
    const menuW = 216;
    const menuH = ctxMenu.entry ? 320 : 124;
    const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
    const vh = typeof window !== "undefined" ? window.innerHeight : 800;
    return {
      left: Math.max(8, Math.min(ctxMenu.x, vw - menuW - 8)),
      top: Math.max(8, Math.min(ctxMenu.y, vh - menuH - 8)),
    };
  });

  function toggleSort(side: PaneSide, col: SortCol): void {
    if (side === "local") {
      localSort =
        localSort.col === col ? { col, asc: !localSort.asc } : { col, asc: true };
    } else {
      remoteSort =
        remoteSort.col === col ? { col, asc: !remoteSort.asc } : { col, asc: true };
    }
  }

  function formatSize(bytes: number, isDir: boolean): string {
    if (isDir) return "—";
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  }

  function joinPath(dir: string, name: string): string {
    if (dir === "/") return `/${name}`;
    return `${dir.replace(/\/+$/, "")}/${name}`;
  }

  /** A path from a field: blanks around it are typing slips, unless a shown folder has that name. */
  function typedPath(value: string): string {
    const shown = [localListing?.path, remoteListing?.path];
    return shown.includes(value) ? value : value.trim();
  }

  async function refreshLocal(path: string | null = localListing?.path ?? null): Promise<void> {
    localLoading = true;
    localError = null;
    try {
      const res = await sftpListLocal(path);
      localListing = res;
      localPathInput = res.path;
      forgetMissing("local", res);
    } catch (err) {
      localError = err instanceof Error ? err.message : String(err);
    } finally {
      localLoading = false;
    }
  }

  async function refreshRemote(path: string | null = remoteListing?.path ?? null): Promise<void> {
    if (!remote) return;
    remoteLoading = true;
    remoteError = null;
    try {
      const res = await sftpListRemote(remote, path);
      remoteListing = res;
      remotePathInput = res.path;
      forgetMissing("remote", res);
    } catch (err) {
      remoteError = err instanceof Error ? err.message : String(err);
    } finally {
      remoteLoading = false;
    }
  }

  function confirmOverwrite(paths: string[], where: string): Promise<boolean> {
    const one = paths.length === 1;
    const listed = paths.slice(0, MAX_LISTED_CONFLICTS);
    if (paths.length > listed.length) listed.push(tr("and {count} more", { count: paths.length - listed.length }));
    return dialogs.confirm({
      title: one ? tr("Overwrite the existing item?") : tr("Overwrite {count} existing items?", { count: paths.length }),
      message: one
        ? tr("This is already {where}. Files are replaced; folders keep what else they hold.", { where })
        : tr("These are already {where}. Files are replaced; folders keep what else they hold.", { where }),
      detail: listed.join("\n"),
      confirmLabel: tr("Overwrite"),
      danger: true,
    });
  }

  /** While it is on, closing the tab asks first and moving it to another window is refused. */
  function setWorking(on: boolean): void {
    transferBusy = on;
    const others = store.sftpTransferTabs.filter((t) => t !== tab.id);
    store.sftpTransferTabs = on ? [...others, tab.id] : others;
  }

  async function startTransfer(
    direction: SftpDirection,
    entries: FileEntryDto[],
    targetDir?: string,
  ): Promise<void> {
    const upload = direction === "upload";
    const shown = upload ? remoteListing : localListing;
    const destDir = targetDir ?? shown?.path;
    if (!remote || !destDir || entries.length === 0) return;
    if (transferBusy) {
      store.showToast(tr("Wait for the current operation to finish"), "error");
      return;
    }
    const browser = remote;
    const items = entries.map(({ path, is_dir, size }) => ({ path, is_dir, size }));
    const run = async (overwrite: boolean): Promise<SftpTransferResultDto> => {
      const id = crypto.randomUUID();
      transfer = { id, direction, label: describeEntries(entries), progress: null, cancelling: false };
      try {
        return await sftpTransfer(browser, id, direction, items, destDir, overwrite, (progress) => {
          if (transfer?.id === id) transfer.progress = progress;
        });
      } finally {
        transfer = null;
      }
    };
    setWorking(true);
    try {
      let result = await run(false);
      if (result.conflicts.length > 0) {
        if (!(await confirmOverwrite(result.conflicts, upload ? tr("on the remote server") : tr("on this computer")))) {
          return;
        }
        result = await run(true);
      }
      const skipped = result.skipped
        ? ` ${trn(result.skipped, "Skipped {n} link or special file.", "Skipped {n} links or special files.")}`
        : "";
      if (result.cancelled) {
        store.showToast(
          upload
            ? tr("Upload cancelled. {done} of {total} files copied.", { done: result.files_done, total: result.files_total })
            : tr("Download cancelled. {done} of {total} files copied.", { done: result.files_done, total: result.files_total }),
        );
      } else {
        store.showToast(
          (upload
            ? tr("Uploaded {what} to {destDir}.", { what: describeEntries(entries), destDir })
            : tr("Downloaded {what} to {destDir}.", { what: describeEntries(entries), destDir })) + skipped,
        );
      }
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      setWorking(false);
      // Also after a failure: some of the files may be there.
      if (upload && destDir === remoteListing?.path) await refreshRemote();
      if (!upload && destDir === localListing?.path) await refreshLocal();
    }
  }

  function cancelTransfer(): void {
    if (!transfer) return;
    transfer.cancelling = true;
    void sftpCancelTransfer(transfer.id);
  }

  const transferPercent = $derived.by(() => {
    const p = transfer?.progress;
    if (!p) return 0;
    if (p.bytes_total > 0) return Math.min(100, Math.floor((p.bytes_done / p.bytes_total) * 100));
    return p.files_total > 0 ? Math.floor((p.files_done / p.files_total) * 100) : 100;
  });

  const transferStatus = $derived.by(() => {
    if (!transfer) return "";
    if (transfer.cancelling) return tr("Cancelling…");
    const p = transfer.progress;
    if (!p) return tr("Preparing…");
    const parts = [
      tr("{done} of {total}", { done: formatSize(Math.min(p.bytes_done, p.bytes_total), false), total: formatSize(p.bytes_total, false) }),
    ];
    if (p.files_total > 1) {
      parts.unshift(tr("File {done} of {files_total}", { done: Math.min(p.files_done + 1, p.files_total), files_total: p.files_total }));
    }
    if (p.rate) parts.push(p.rate);
    return parts.join(" · ");
  });

  async function openViewEdit(side: PaneSide, entry: FileEntryDto): Promise<void> {
    if (entry.is_dir || transferBusy) return;
    transferBusy = true;
    transferNote = tr("Opening {name}…", { name: entry.name });
    try {
      let content = "";
      if (side === "local") {
        content = await sftpReadLocalFile(entry.path);
      } else if (remote) {
        content = await sftpReadRemoteFile(remote, entry.path);
      }
      editorState = { side, entry, content, original: content, saving: false };
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      transferBusy = false;
      transferNote = null;
    }
  }

  async function handleSaveEditor(ed: SftpEditorState): Promise<void> {
    if (!editorState) return;
    editorState = { ...ed, saving: true };
    try {
      if (ed.side === "local") {
        await sftpWriteLocalFile(ed.entry.path, ed.content);
        await refreshLocal();
      } else if (remote) {
        await sftpWriteRemoteFile(remote, ed.entry.path, ed.content);
        await refreshRemote();
      }
      store.showToast(tr("Saved \"{name}\"", { name: ed.entry.name }));
      editorState = { ...ed, original: ed.content, saving: false };
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
      editorState = { ...ed, saving: false };
    }
  }

  async function handleOpenWith(side: PaneSide, entry: FileEntryDto): Promise<void> {
    if (transferBusy) return;
    transferBusy = true;
    transferNote = tr("Opening {name}…", { name: entry.name });
    try {
      if (side === "local") {
        await sftpOpenLocal(entry.path);
      } else if (remote && !entry.is_dir) {
        await sftpOpenRemote(remote, entry.path);
      }
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      transferBusy = false;
      transferNote = null;
    }
  }

  async function handleSubmitPrompt(p: SftpPromptState): Promise<void> {
    if (transferBusy) return;
    promptState = null;

    if (p.kind === "transfer_to") {
      await startTransfer(
        p.side === "remote" ? "download" : "upload",
        p.entries,
        typedPath(p.value),
      );
      return;
    }

    transferBusy = true;
    try {
      if (p.kind === "delete") {
        const what = describeEntries(p.entries);
        transferNote = tr("Deleting {what}…", { what });
        try {
          if (p.side === "local") {
            for (const entry of p.entries) await sftpDeleteLocal(entry.path);
          } else if (remote) {
            const items = p.entries.map(({ path, is_dir, size }) => ({ path, is_dir, size }));
            await sftpDeleteRemote(remote, items);
          }
          store.showToast(p.side === "remote" ? tr("Deleted remote {what}", { what }) : tr("Deleted {what}", { what }));
        } finally {
          // Also after a failure: some of the items may be gone.
          await (p.side === "local" ? refreshLocal() : refreshRemote());
        }
      } else if (p.kind === "mkdir") {
        const name = p.value.trim();
        if (p.side === "local" && localListing) {
          await sftpMkdirLocal(joinPath(localListing.path, name));
          store.showToast(tr("Created folder \"{name}\"", { name }));
          await refreshLocal();
        } else if (p.side === "remote" && remoteListing && remote) {
          await sftpMkdirRemote(remote, joinPath(remoteListing.path, name));
          store.showToast(tr("Created remote folder \"{name}\"", { name }));
          await refreshRemote();
        }
      } else if (p.kind === "rename") {
        const name = p.value.trim();
        const listing = p.side === "local" ? localListing : remoteListing;
        const browser = remote;
        if (!listing || p.value === p.entry.name || (p.side === "remote" && !browser)) return;
        const target = joinPath(listing.path, name);
        const rename = (overwrite: boolean): Promise<boolean> =>
          p.side === "remote" && browser
            ? sftpRenameRemote(browser, p.entry.path, target, overwrite)
            : sftpRenameLocal(p.entry.path, target, overwrite);
        if (!(await rename(false))) {
          const where = p.side === "local" ? tr("on this computer") : tr("on the remote server");
          if (!(await confirmOverwrite([target], where))) return;
          await rename(true);
        }
        if (p.side === "local") {
          store.showToast(tr("Renamed to \"{name}\"", { name }));
          await refreshLocal();
        } else {
          store.showToast(tr("Renamed remote item to \"{name}\"", { name }));
          await refreshRemote();
        }
      }
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    } finally {
      transferBusy = false;
      transferNote = null;
    }
  }

  async function handleApplyChmod(ch: SftpChmodState): Promise<void> {
    if (!chmodState) return;
    chmodState = { ...ch, saving: true };
    try {
      if (ch.side === "local") {
        await sftpChmodLocal(ch.entry.path, ch.octal.trim());
        await refreshLocal();
      } else if (remote) {
        await sftpChmodRemote(remote, ch.entry.path, ch.octal.trim());
        await refreshRemote();
      }
      store.showToast(tr("Updated permissions on \"{name}\" to {octal}", { name: ch.entry.name, octal: ch.octal.trim() }));
      chmodState = null;
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
      chmodState = { ...ch, saving: false };
    }
  }

  function handleCopyPath(path: string): void {
    void store.copyText(tr("Path"), path);
  }

  function openRowContextMenu(e: MouseEvent, side: PaneSide, entry: FileEntryDto): void {
    e.preventDefault();
    e.stopPropagation();
    if (!isSelected(side, entry)) selectOnly(side, entry);
    ctxMenu = { x: e.clientX, y: e.clientY, side, entry };
  }

  function openPaneContextMenu(e: MouseEvent, side: PaneSide): void {
    e.preventDefault();
    ctxMenu = { x: e.clientX, y: e.clientY, side, entry: null };
  }

  function closeContextMenu(): void {
    ctxMenu = null;
  }

  /** Uploads what was dragged here from the Finder or another file manager. */
  async function uploadDropped(dropped: Dropped[]): Promise<void> {
    if (dropped.length === 0) return;
    if (transferBusy) {
      store.showToast(tr("Wait for the current operation to finish"), "error");
      return;
    }
    // Where the user let go, even if another folder is opened while the files are read.
    const destDir = remoteListing?.path;
    let copied;
    setWorking(true);
    try {
      copied = await copyDropped(dropped, (name) => (transferNote = tr("Reading {name}…", { name })));
    } catch (err) {
      store.showToast(tr("Could not read the dropped files: {error}", { error: err instanceof Error ? err.message : String(err) }), "error");
      return;
    } finally {
      setWorking(false);
      transferNote = null;
    }
    // Nothing is sent for a tab that was closed meanwhile.
    if (!closed) await startTransfer("upload", copied.entries, destDir);
    await copied.release().catch(() => undefined);
  }

  function handleDropOnPane(e: DragEvent, targetSide: PaneSide): void {
    e.preventDefault();
    const src = dragSource;
    dragSource = null;
    dragOverSide = null;
    if (!src && targetSide === "remote" && hasFiles(e)) {
      void uploadDropped(entriesOfDrop(e));
      return;
    }
    if (!src || src.side === targetSide) return;
    void startTransfer(targetSide === "remote" ? "upload" : "download", src.entries);
  }

  function handleWindowKeydown(e: KeyboardEvent): void {
    if (!visible) return;
    if (e.key === "Escape" && ctxMenu) {
      ctxMenu = null;
      return;
    }
    if (promptState || editorState || chmodState || propertiesState) return;
    const tag = (e.target as HTMLElement | null)?.tagName?.toLowerCase();
    if (tag === "input" || tag === "textarea") return;

    if ((e.metaKey || e.ctrlKey) && e.shiftKey && e.key === ".") {
      e.preventDefault();
      showHidden = !showHidden;
      return;
    }
    if (!hasFocus || dialogs.current) return;
    if (e.key === "F2" && singleSelected) {
      e.preventDefault();
      const entry = selectedEntries[0];
      promptState = { kind: "rename", side: selectedSide, entry, value: entry.name };
      return;
    }
    if ((e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "a") {
      e.preventDefault();
      const shown = selectedSide === "local" ? visibleLocalEntries : visibleRemoteEntries;
      selection = { paths: shown.map((entry) => entry.path), anchor: shown[0]?.path ?? null };
      return;
    }
    const deletes = e.key === "Delete" || (e.metaKey && e.key === "Backspace");
    if (deletes && selectedEntries.length > 0 && !transferBusy) {
      e.preventDefault();
      promptState = { kind: "delete", side: selectedSide, entries: selectedEntries };
    }
  }

  /** The file whose edits closing this tab would lose. */
  const unsavedFile = $derived(
    editorState && editorState.content !== editorState.original ? editorState.entry.name : null,
  );
  $effect(() => {
    if (unsavedFile === null) return;
    const id = tab.id;
    store.unsavedEdits[id] = unsavedFile;
    return () => {
      delete store.unsavedEdits[id];
    };
  });

  onMount(() => {
    void Promise.all([refreshLocal(null), refreshRemote(null)]);
  });

  // Also stops a transfer that is still running.
  let closed = false;
  onDestroy(() => {
    closed = true;
    void sftpClose(browserId);
  });
</script>

<svelte:window
  onkeydown={handleWindowKeydown}
  onpointerdown={(e) => (hasFocus = rootEl?.contains(e.target as Node) ?? false)}
  onclick={() => {
    if (ctxMenu) ctxMenu = null;
  }}
/>

<div bind:this={rootEl} class={["sftp-root", !visible && "hidden"]}>
  <header class="sftp-topbar">
    <div class="host-info">
      <span class="proto-pill">SFTP</span>
      <strong>{conn?.name ?? tab.title}</strong>
      {#if sftpUri}
        <span class="host-dot">·</span>
        <span class="host-sub">{sftpUri}</span>
      {/if}
    </div>

    <div class="top-actions">
      {#if transferNote}
        <span class="transfer-pill">{transferNote}</span>
      {/if}

      {#if canOpenSshTerminal && conn}
        <button
          type="button"
          class="tb-btn"
          title={tr("Open SSH terminal to this host")}
          onclick={() => void store.openSshTerminal(conn)}
        >
          {tr("SSH Terminal")}
        </button>
      {/if}

      <button
        type="button"
        class="tb-btn"
        title={tr("Refresh both panes")}
        onclick={() => void Promise.all([refreshLocal(), refreshRemote()])}
      >
        <svg class="btn-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5">
          <path
            d="M13.2 8a5.2 5.2 0 1 1-1.3-3.45M13.2 2.8v2.6h-2.6"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </svg>
        {tr("Refresh Both")}
      </button>
    </div>
  </header>

  <div class="dual-panes">
    <!-- LOCAL PANE -->
    <section
      class={["pane", dragOverSide === "local" && "drop-target"]}
      aria-label={tr("Local files")}
      ondragover={(e) => {
        if (dragSource?.side === "remote") {
          e.preventDefault();
          dragOverSide = "local";
        }
      }}
      ondragleave={() => {
        if (dragOverSide === "local") dragOverSide = null;
      }}
      ondrop={(e) => handleDropOnPane(e, "local")}
    >
      <div class="pane-header">
        <span class="pane-label">{tr("LOCAL")}</span>
        <form
          class="path-form"
          onsubmit={(e) => {
            e.preventDefault();
            void refreshLocal(typedPath(localPathInput));
          }}
        >
          <button
            type="button"
            class="icon-btn"
            title={tr("Parent directory")}
            aria-label={tr("Local parent directory")}
            disabled={!localListing?.parent}
            onclick={() => localListing?.parent && void refreshLocal(localListing.parent)}
          >
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.55">
              <path d="M8 12.5V3.5M4.5 7 8 3.5 11.5 7" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
          </button>
          <input
            type="text"
            class="path-input"
            aria-label={tr("Local directory path")}
            bind:value={localPathInput}
          />
          <button
            type="button"
            class="folder-btn"
            title={tr("New local folder")}
            onclick={() => (promptState = { kind: "mkdir", side: "local", value: "" })}
          >
            {tr("+ Folder")}
          </button>
          <button
            type="button"
            class={["icon-btn", localLoading && "spinning"]}
            title={tr("Refresh local directory")}
            aria-label={tr("Refresh local")}
            onclick={() => void refreshLocal()}
          >
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5">
              <path
                d="M13.2 8a5.2 5.2 0 1 1-1.3-3.45M13.2 2.8v2.6h-2.6"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </svg>
          </button>
        </form>
      </div>

      <div class="pane-filter">
        <input
          type="search"
          class="filter-input"
          placeholder={tr("Filter local files...")}
          bind:value={localFilter}
        />
        {#if selectedSide === "local" && selectedEntries.length > 1}
          <span class="sel-count">{tr("{count} selected", { count: selectedEntries.length })}</span>
        {/if}
      </div>

      <div
        class="table-wrap"
        role="region"
        aria-label={tr("Local file list")}
        oncontextmenu={(e) => openPaneContextMenu(e, "local")}
      >
        {#if localError}
          <div class="pane-msg error">{localError}</div>
        {:else if localLoading && !localListing}
          <div class="pane-msg">{tr("Loading local directory…")}</div>
        {:else if visibleLocalEntries.length === 0}
          <div class="pane-msg">{tr("Empty folder")}</div>
        {:else}
          <table>
            <colgroup>
              <col class="col-name" />
              <col class="col-size" />
              <col class="col-mod" />
              <col class="col-perm" />
            </colgroup>
            <thead>
              <tr>
                <th>
                  <button type="button" class="th-sort" onclick={() => toggleSort("local", "name")}>
                    {tr("Name")}
                  </button>
                </th>
                <th class="num">
                  <button
                    type="button"
                    class="th-sort num"
                    onclick={() => toggleSort("local", "size")}
                  >
                    {tr("Size")}
                  </button>
                </th>
                <th>
                  <button
                    type="button"
                    class="th-sort"
                    onclick={() => toggleSort("local", "modified")}
                  >
                    {tr("Modified")}
                  </button>
                </th>
                <th>{tr("Permissions")}</th>
              </tr>
            </thead>
            <tbody>
              {#each visibleLocalEntries as entry (entry.path)}
                <tr
                  class={[isSelected("local", entry) && "selected"]}
                  aria-selected={isSelected("local", entry)}
                  draggable="true"
                  ondragstart={() => startRowDrag("local", entry)}
                  ondragend={() => {
                    dragSource = null;
                    dragOverSide = null;
                  }}
                  onclick={(e) => handleRowClick(e, "local", entry)}
                  ondblclick={() => {
                    if (entry.is_dir) {
                      void refreshLocal(entry.path);
                    } else {
                      void openViewEdit("local", entry);
                    }
                  }}
                  oncontextmenu={(e) => openRowContextMenu(e, "local", entry)}
                >
                  <td class="name-cell" title={entry.path}>
                    <span class="entry-ico" aria-hidden="true">
                      {#if entry.is_dir}
                        <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                          <path
                            d="M2.2 4.3A1.3 1.3 0 0 1 3.5 3h2.8l1.3 1.5h4.9a1.3 1.3 0 0 1 1.3 1.3v5.9a1.3 1.3 0 0 1-1.3 1.3h-9a1.3 1.3 0 0 1-1.3-1.3V4.3Z"
                            stroke-linejoin="round"
                          />
                        </svg>
                      {:else}
                        <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                          <path
                            d="M4 2.2h5.2l3 3v8.6a.9.9 0 0 1-.9.9H4a.9.9 0 0 1-.9-.9V3.1a.9.9 0 0 1 .9-.9Z"
                            stroke-linejoin="round"
                          />
                          <path d="M9.2 2.2v3h3" stroke-linejoin="round" />
                        </svg>
                      {/if}
                    </span>
                    <span class="entry-name">{entry.name}</span>
                  </td>
                  <td class="num meta-cell">{formatSize(entry.size, entry.is_dir)}</td>
                  <td class="meta-cell">{entry.modified}</td>
                  <td class="mono meta-cell">{entry.permissions}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
      </div>
    </section>

    <!-- REMOTE PANE -->
    <section
      class={["pane", dragOverSide === "remote" && "drop-target"]}
      aria-label={tr("Remote files")}
      ondragover={(e) => {
        if (dragSource?.side === "local" || (!dragSource && hasFiles(e))) {
          e.preventDefault();
          dragOverSide = "remote";
        }
      }}
      ondragleave={() => {
        if (dragOverSide === "remote") dragOverSide = null;
      }}
      ondrop={(e) => handleDropOnPane(e, "remote")}
    >
      <div class="pane-header">
        <span class="pane-label">{tr("REMOTE")}</span>
        <form
          class="path-form"
          onsubmit={(e) => {
            e.preventDefault();
            void refreshRemote(typedPath(remotePathInput));
          }}
        >
          <button
            type="button"
            class="icon-btn"
            title={tr("Parent directory")}
            aria-label={tr("Remote parent directory")}
            disabled={!remoteListing?.parent}
            onclick={() => remoteListing?.parent && void refreshRemote(remoteListing.parent)}
          >
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.55">
              <path d="M8 12.5V3.5M4.5 7 8 3.5 11.5 7" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
          </button>
          <input
            type="text"
            class="path-input"
            aria-label={tr("Remote directory path")}
            bind:value={remotePathInput}
          />
          <button
            type="button"
            class="folder-btn"
            title={tr("New remote folder")}
            disabled={!remoteListing}
            onclick={() => (promptState = { kind: "mkdir", side: "remote", value: "" })}
          >
            {tr("+ Folder")}
          </button>
          <button
            type="button"
            class={["icon-btn", remoteLoading && "spinning"]}
            title={tr("Refresh remote directory")}
            aria-label={tr("Refresh remote")}
            onclick={() => void refreshRemote()}
          >
            <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5">
              <path
                d="M13.2 8a5.2 5.2 0 1 1-1.3-3.45M13.2 2.8v2.6h-2.6"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </svg>
          </button>
        </form>
      </div>

      <div class="pane-filter">
        <input
          type="search"
          class="filter-input"
          placeholder={tr("Filter remote files...")}
          bind:value={remoteFilter}
        />
        {#if selectedSide === "remote" && selectedEntries.length > 1}
          <span class="sel-count">{tr("{count} selected", { count: selectedEntries.length })}</span>
        {/if}
      </div>

      <div
        class="table-wrap"
        role="region"
        aria-label={tr("Remote file list")}
        oncontextmenu={(e) => openPaneContextMenu(e, "remote")}
      >
        {#if remoteError}
          <div class="pane-msg error">
            <strong>{tr("SFTP connection error")}</strong>
            <span>{remoteError}</span>
            <button type="button" class="tb-btn" onclick={() => void refreshRemote(null)}>
              {tr("Retry")}
            </button>
          </div>
        {:else if remoteLoading && !remoteListing}
          <div class="pane-msg">{tr("Connecting via SFTP…")}</div>
        {:else if visibleRemoteEntries.length === 0}
          <div class="pane-msg">{tr("Empty directory")}</div>
        {:else}
          <table>
            <colgroup>
              <col class="col-name" />
              <col class="col-size" />
              <col class="col-mod" />
              <col class="col-perm" />
            </colgroup>
            <thead>
              <tr>
                <th>
                  <button
                    type="button"
                    class="th-sort"
                    onclick={() => toggleSort("remote", "name")}
                  >
                    {tr("Name")}
                  </button>
                </th>
                <th class="num">
                  <button
                    type="button"
                    class="th-sort num"
                    onclick={() => toggleSort("remote", "size")}
                  >
                    {tr("Size")}
                  </button>
                </th>
                <th>
                  <button
                    type="button"
                    class="th-sort"
                    onclick={() => toggleSort("remote", "modified")}
                  >
                    {tr("Modified")}
                  </button>
                </th>
                <th>{tr("Permissions")}</th>
              </tr>
            </thead>
            <tbody>
              {#each visibleRemoteEntries as entry (entry.path)}
                <tr
                  class={[isSelected("remote", entry) && "selected"]}
                  aria-selected={isSelected("remote", entry)}
                  draggable="true"
                  ondragstart={() => startRowDrag("remote", entry)}
                  ondragend={() => {
                    dragSource = null;
                    dragOverSide = null;
                  }}
                  onclick={(e) => handleRowClick(e, "remote", entry)}
                  ondblclick={() => {
                    if (entry.is_dir) {
                      void refreshRemote(entry.path);
                    } else if (entry.is_symlink && remote) {
                      void sftpListRemote(remote, entry.path)
                        .then((res) => {
                          remoteListing = res;
                          remotePathInput = res.path;
                          selection = NO_SELECTION;
                        })
                        .catch(() => openViewEdit("remote", entry));
                    } else {
                      void openViewEdit("remote", entry);
                    }
                  }}
                  oncontextmenu={(e) => openRowContextMenu(e, "remote", entry)}
                >
                  <td class="name-cell" title={entry.path}>
                    <span class="entry-ico" aria-hidden="true">
                      {#if entry.is_dir}
                        <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                          <path
                            d="M2.2 4.3A1.3 1.3 0 0 1 3.5 3h2.8l1.3 1.5h4.9a1.3 1.3 0 0 1 1.3 1.3v5.9a1.3 1.3 0 0 1-1.3 1.3h-9a1.3 1.3 0 0 1-1.3-1.3V4.3Z"
                            stroke-linejoin="round"
                          />
                        </svg>
                      {:else}
                        <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35">
                          <path
                            d="M4 2.2h5.2l3 3v8.6a.9.9 0 0 1-.9.9H4a.9.9 0 0 1-.9-.9V3.1a.9.9 0 0 1 .9-.9Z"
                            stroke-linejoin="round"
                          />
                          <path d="M9.2 2.2v3h3" stroke-linejoin="round" />
                        </svg>
                      {/if}
                    </span>
                    <span class="entry-name">{entry.name}</span>
                  </td>
                  <td class="num meta-cell">{formatSize(entry.size, entry.is_dir)}</td>
                  <td class="meta-cell">{entry.modified}</td>
                  <td class="mono meta-cell">{entry.permissions}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
      </div>
    </section>
  </div>

  {#if transfer}
    <div class="transfer-bar" role="status" aria-label={tr("File transfer")}>
      <div class="transfer-text">
        <span class="transfer-name">
          {transfer.direction === "upload" ? tr("Uploading") : tr("Downloading")}
          {transfer.progress?.current || transfer.label}
        </span>
        <span class="transfer-status">{transferStatus}</span>
      </div>
      <progress class="transfer-meter" max="100" value={transferPercent} aria-label={tr("Progress")}
      ></progress>
      <span class="transfer-percent">{transferPercent}%</span>
      <button type="button" class="tb-btn" disabled={transfer.cancelling} onclick={cancelTransfer}>
        {tr("Cancel")}
      </button>
    </div>
  {/if}

  <!-- Right-click Context Menu (Mockup 2 exact layout) -->
  {#if ctxMenu}
    <div
      class="ctx-menu"
      role="menu"
      tabindex="-1"
      style={`left:${clampedCtxPos.left}px;top:${clampedCtxPos.top}px`}
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        if (e.key === "Escape") closeContextMenu();
      }}
    >
      {#if ctxEntry}
        {#if ctxSide === "remote"}
          <button
            type="button"
            class="ctx-item"
            role="menuitem"
            disabled={!localListing || transferBusy}
            onclick={() => {
              const targets = selectedEntries;
              closeContextMenu();
              void startTransfer("download", targets);
            }}
          >
            <svg class="ctx-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4">
              <path d="M8 2.5v7.2M5.2 7.2 8 10l2.8-2.8M2.8 11.2v1.6a.8.8 0 0 0 .8.8h8.8a.8.8 0 0 0 .8-.8v-1.6" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
            <span>{ctxCount ? tr("Download {ctxCount} Items", { ctxCount }) : tr("Download")}</span>
          </button>

          <button
            type="button"
            class="ctx-item"
            role="menuitem"
            disabled={transferBusy}
            onclick={() => {
              const targets = selectedEntries;
              closeContextMenu();
              promptState = {
                kind: "transfer_to",
                side: "remote",
                entries: targets,
                value: localListing?.path ?? "~",
              };
            }}
          >
            <svg class="ctx-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4">
              <path d="M8 2.5v7.2M5.2 7.2 8 10l2.8-2.8M3 13.2h10" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
            <span>{ctxCount ? tr("Download {ctxCount} Items to...", { ctxCount }) : tr("Download to...")}</span>
          </button>
        {:else}
          <button
            type="button"
            class="ctx-item"
            role="menuitem"
            disabled={!remoteListing || transferBusy}
            onclick={() => {
              const targets = selectedEntries;
              closeContextMenu();
              void startTransfer("upload", targets);
            }}
          >
            <svg class="ctx-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4">
              <path d="M8 9.8V2.6M5.2 5.4 8 2.6l2.8 2.8M2.8 11.2v1.6a.8.8 0 0 0 .8.8h8.8a.8.8 0 0 0 .8-.8v-1.6" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
            <span>{ctxCount ? tr("Upload {ctxCount} Items", { ctxCount }) : tr("Upload")}</span>
          </button>

          <button
            type="button"
            class="ctx-item"
            role="menuitem"
            disabled={transferBusy}
            onclick={() => {
              const targets = selectedEntries;
              closeContextMenu();
              promptState = {
                kind: "transfer_to",
                side: "local",
                entries: targets,
                value: remoteListing?.path ?? "/",
              };
            }}
          >
            <svg class="ctx-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4">
              <path d="M8 9.8V2.6M5.2 5.4 8 2.6l2.8 2.8M3 13.2h10" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
            <span>{ctxCount ? tr("Upload {ctxCount} Items to...", { ctxCount }) : tr("Upload to...")}</span>
          </button>
        {/if}

        <button
          type="button"
          class="ctx-item"
          role="menuitem"
          disabled={!singleSelected || ctxEntry.is_dir || transferBusy}
          onclick={() => {
            const target = ctxEntry;
            const side = ctxSide;
            closeContextMenu();
            void openViewEdit(side, target);
          }}
        >
          <svg class="ctx-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4">
            <path d="M11.3 2.7a1.5 1.5 0 0 1 2.1 2.1L6 12.2l-3 .8.8-3 7.5-7.3Z" stroke-linejoin="round" />
          </svg>
          <span>{tr("View / Edit")}</span>
        </button>

        <button
          type="button"
          class="ctx-item"
          role="menuitem"
          disabled={!singleSelected || (ctxSide === "remote" && ctxEntry.is_dir) || transferBusy}
          onclick={() => {
            const target = ctxEntry;
            const side = ctxSide;
            closeContextMenu();
            void handleOpenWith(side, target);
          }}
        >
          <svg class="ctx-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4">
            <path d="M9.5 2.5h4v4M13.5 2.5 7.5 8.5M12 9v3.6a.9.9 0 0 1-.9.9H3.4a.9.9 0 0 1-.9-.9V4.9a.9.9 0 0 1 .9-.9H7" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
          <span>{tr("Open with...")}</span>
        </button>

        <div class="ctx-sep"></div>

        <button
          type="button"
          class="ctx-item"
          role="menuitem"
          disabled={!singleSelected || transferBusy}
          onclick={() => {
            const target = ctxEntry;
            const side = ctxSide;
            closeContextMenu();
            promptState = { kind: "rename", side, entry: target, value: target.name };
          }}
        >
          <svg class="ctx-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4">
            <path d="M11.2 2.8a1.4 1.4 0 0 1 2 2L5.6 12.4l-2.6.6.6-2.6 7.6-7.6Z" stroke-linejoin="round" />
            <path d="M9.6 4.4 11.6 6.4" />
          </svg>
          <span>{tr("Rename")}</span>
        </button>

        <button
          type="button"
          class="ctx-item danger"
          role="menuitem"
          disabled={transferBusy}
          onclick={() => {
            const targets = selectedEntries;
            const side = ctxSide;
            closeContextMenu();
            promptState = { kind: "delete", side, entries: targets };
          }}
        >
          <svg class="ctx-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4">
            <path d="M2.8 4.4h10.4M6 4.4V3a.8.8 0 0 1 .8-.8h2.4a.8.8 0 0 1 .8.8v1.4M4.3 4.4l.6 8.3a1 1 0 0 0 1 .9h4.2a1 1 0 0 0 1-.9l.6-8.3M6.8 7v4M9.2 7v4" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
          <span>{ctxCount ? tr("Delete {ctxCount} Items", { ctxCount }) : tr("Delete")}</span>
        </button>

        <button
          type="button"
          class="ctx-item"
          role="menuitem"
          onclick={() => {
            const path = selectedEntries.map((e) => e.path).join("\n");
            closeContextMenu();
            handleCopyPath(path);
          }}
        >
          <svg class="ctx-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4">
            <rect x="5.4" y="5.4" width="7.8" height="7.8" rx="1.3" />
            <path d="M10.6 5.4V3.8a1.2 1.2 0 0 0-1.2-1.2H3.8a1.2 1.2 0 0 0-1.2 1.2v5.6a1.2 1.2 0 0 0 1.2 1.2h1.6" />
          </svg>
          <span>{ctxCount ? tr("Copy Paths") : tr("Copy Path")}</span>
        </button>

        <div class="ctx-sep"></div>

        <button
          type="button"
          class="ctx-item"
          role="menuitem"
          disabled={!singleSelected || transferBusy}
          onclick={() => {
            const target = ctxEntry;
            const side = ctxSide;
            closeContextMenu();
            chmodState = {
              side,
              entry: target,
              octal: symbolicToOctal(target.permissions),
              saving: false,
            };
          }}
        >
          <svg class="ctx-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4">
            <circle cx="5.4" cy="10.2" r="2.7" />
            <path d="M7.4 8.2 13 2.6M11 4.6l1.8 1.8M9.5 6.1l1.5 1.5" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
          <span>{tr("Permissions (chmod)...")}</span>
        </button>

        <button
          type="button"
          class="ctx-item"
          role="menuitem"
          disabled={!singleSelected}
          onclick={() => {
            const target = ctxEntry;
            const side = ctxSide;
            closeContextMenu();
            propertiesState = { side, entry: target };
          }}
        >
          <svg class="ctx-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4">
            <circle cx="8" cy="8" r="5.6" />
            <path d="M8 7.2v3.6M8 5.2h.01" stroke-linecap="round" />
          </svg>
          <span>{tr("Properties")}</span>
        </button>
      {:else}
        <button
          type="button"
          class="ctx-item"
          role="menuitem"
          onclick={() => {
            const side = ctxMenu?.side ?? "local";
            closeContextMenu();
            promptState = { kind: "mkdir", side, value: "" };
          }}
        >
          <span>{tr("New Folder...")}</span>
        </button>
        <button
          type="button"
          class="ctx-item"
          role="menuitem"
          onclick={() => {
            const side = ctxMenu?.side ?? "local";
            closeContextMenu();
            if (side === "local") void refreshLocal();
            else void refreshRemote();
          }}
        >
          <span>{tr("Refresh")}</span>
        </button>
        <div class="ctx-sep"></div>
        <button
          type="button"
          class="ctx-item"
          role="menuitem"
          onclick={() => {
            closeContextMenu();
            showHidden = !showHidden;
          }}
        >
          <span>{showHidden ? tr("✓ Show Hidden Files") : tr("Show Hidden Files")}</span>
        </button>
      {/if}
    </div>
  {/if}

  <SftpOverlays
    bind:prompt={promptState}
    bind:editor={editorState}
    bind:chmod={chmodState}
    bind:properties={propertiesState}
    busy={transferBusy}
    {visible}
    onSubmitPrompt={handleSubmitPrompt}
    onSaveEditor={handleSaveEditor}
    onApplyChmod={handleApplyChmod}
    onCopyPath={handleCopyPath}
  />
</div>

<style>
  .sftp-root {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: var(--bg-app);
    user-select: none;
  }

  .sftp-root.hidden {
    display: none;
  }

  /* ── Topbar ── */
  .sftp-topbar {
    height: 44px;
    padding: 0 14px;
    background: var(--bg-chrome);
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-shrink: 0;
  }

  .host-info {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .proto-pill {
    font-size: 10.5px;
    font-weight: 600;
    padding: 2px 7px;
    border-radius: 5px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    letter-spacing: 0.04em;
    flex-shrink: 0;
  }

  .host-info strong {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
  }

  .host-dot {
    color: var(--text-muted);
    font-size: 13px;
  }

  .host-sub {
    font-size: 12px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .top-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .transfer-pill {
    font-size: 11.5px;
    color: var(--accent-blue);
    background: color-mix(in srgb, var(--accent-blue) 14%, transparent);
    border: 1px solid color-mix(in srgb, var(--accent-blue) 35%, transparent);
    padding: 3px 9px;
    border-radius: 99px;
  }

  .tb-btn {
    height: 28px;
    padding: 0 11px;
    border-radius: 6px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    white-space: nowrap;
  }

  .tb-btn:hover {
    background: var(--bg-hover);
    border-color: var(--border-strong);
    color: var(--text-primary);
  }

  .btn-ico {
    width: 13px;
    height: 13px;
    color: var(--text-secondary);
  }

  /* ── Dual Panes ── */
  .dual-panes {
    flex: 1;
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    min-height: 0;
  }

  .pane {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    border-right: 1px solid var(--border-subtle);
    background: var(--bg-app);
    transition: box-shadow 0.12s ease;
  }

  .pane:last-child {
    border-right: none;
  }

  .pane.drop-target {
    box-shadow: inset 0 0 0 2px var(--accent-blue);
    background: color-mix(in srgb, var(--accent-blue) 6%, var(--bg-app));
  }

  .pane-header {
    padding: 9px 10px 7px;
    display: flex;
    align-items: center;
    gap: 6px;
    background: var(--bg-chrome);
  }

  .pane-label {
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.04em;
    padding: 5px 8px;
    border-radius: 5px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    flex-shrink: 0;
    line-height: 1;
  }

  .path-form {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .icon-btn {
    width: 28px;
    height: 28px;
    padding: 0;
    border-radius: 6px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    cursor: pointer;
  }

  .icon-btn svg {
    width: 14px;
    height: 14px;
  }

  .icon-btn:hover:not(:disabled) {
    background: var(--bg-hover);
    border-color: var(--border-strong);
    color: var(--text-primary);
  }

  .icon-btn:disabled {
    opacity: 0.35;
    cursor: not-allowed;
  }

  .icon-btn.spinning svg {
    animation: spin 0.9s linear infinite;
  }

  @keyframes spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  .path-input {
    flex: 1;
    min-width: 0;
    height: 28px;
    padding: 0 10px;
    border-radius: 6px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 12px;
    outline: none;
    user-select: text;
  }

  .path-input:focus {
    border-color: var(--accent-blue);
  }

  .folder-btn {
    height: 28px;
    padding: 0 10px;
    border-radius: 6px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 500;
    flex-shrink: 0;
    white-space: nowrap;
    cursor: pointer;
  }

  .folder-btn:hover:not(:disabled) {
    background: var(--bg-hover);
    border-color: var(--border-strong);
    color: var(--text-primary);
  }

  .folder-btn:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }

  .pane-filter {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 10px 9px;
    background: var(--bg-chrome);
    border-bottom: 1px solid var(--border-subtle);
  }

  .filter-input {
    width: 100%;
    height: 29px;
    padding: 0 10px;
    border-radius: 6px;
    background: var(--bg-app);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 12px;
    outline: none;
    user-select: text;
  }

  .sel-count {
    font-size: 11.5px;
    color: var(--text-secondary);
    white-space: nowrap;
  }

  .filter-input::placeholder {
    color: var(--text-muted);
  }

  .filter-input:focus {
    border-color: var(--accent-blue);
  }

  /* ── File Table ── */
  .table-wrap {
    flex: 1;
    overflow: auto;
    min-height: 0;
    background: var(--bg-app);
  }

  table {
    width: 100%;
    table-layout: fixed;
    border-collapse: collapse;
    font-size: 12.5px;
  }

  .col-name {
    width: auto;
  }

  .col-size {
    width: 74px;
  }

  .col-mod {
    width: 110px;
  }

  .col-perm {
    width: 96px;
  }

  thead th {
    position: sticky;
    top: 0;
    z-index: 2;
    background: var(--bg-chrome);
    color: var(--text-muted);
    font-weight: 500;
    font-size: 11.5px;
    text-align: left;
    padding: 7px 10px;
    border-bottom: 1px solid var(--border-subtle);
    white-space: nowrap;
  }

  thead th.num {
    text-align: right;
  }

  .th-sort {
    background: none;
    border: none;
    padding: 0;
    color: inherit;
    font: inherit;
    cursor: pointer;
    display: inline-flex;
    align-items: center;
  }

  .th-sort.num {
    margin-left: auto;
  }

  .th-sort:hover {
    color: var(--text-primary);
  }

  tbody tr {
    cursor: default;
    border-bottom: 1px solid var(--border-subtle);
    transition: background-color 0.08s ease;
  }

  tbody tr:hover {
    background: var(--bg-hover);
  }

  tbody tr.selected {
    background: color-mix(in srgb, var(--accent-blue) 18%, transparent);
    box-shadow:
      inset 0 1px 0 color-mix(in srgb, var(--accent-blue) 45%, transparent),
      inset 0 -1px 0 color-mix(in srgb, var(--accent-blue) 45%, transparent);
  }

  tbody tr.selected:hover {
    background: color-mix(in srgb, var(--accent-blue) 24%, transparent);
  }

  td {
    padding: 6px 10px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text-primary);
  }

  .name-cell {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .entry-ico {
    width: 15px;
    height: 15px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .entry-ico svg {
    width: 14px;
    height: 14px;
  }

  .entry-name {
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text-primary);
  }

  .num {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }

  .meta-cell {
    color: var(--text-secondary);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }

  tbody tr.selected .meta-cell,
  tbody tr.selected .entry-name,
  tbody tr.selected .entry-ico {
    color: var(--text-primary);
  }

  .mono {
    font-family: var(--font-mono);
    font-size: 11.5px;
  }

  .pane-msg {
    padding: 36px 20px;
    color: var(--text-muted);
    font-size: 12.5px;
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 10px;
  }

  .pane-msg.error {
    color: var(--status-red);
  }

  /* ── Transfer in progress ── */
  .transfer-bar {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 14px;
    background: var(--bg-chrome);
    border-top: 1px solid var(--border-subtle);
    font-size: 12px;
    flex-shrink: 0;
  }

  .transfer-text {
    flex: 1;
    min-width: 0;
    display: flex;
    justify-content: space-between;
    gap: 12px;
  }

  .transfer-name {
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .transfer-status,
  .transfer-percent {
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .transfer-percent {
    min-width: 34px;
    text-align: right;
  }

  .transfer-meter {
    width: 180px;
    height: 6px;
    flex-shrink: 0;
    appearance: none;
    border: none;
    border-radius: 99px;
    overflow: hidden;
    background: var(--bg-elevated);
  }

  .transfer-meter::-webkit-progress-bar {
    background: var(--bg-elevated);
  }

  .transfer-meter::-webkit-progress-value {
    background: var(--accent-blue);
  }

  .tb-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  /* ── Floating Context Menu (Mockup 2) ── */
  .ctx-menu {
    position: fixed;
    z-index: 800;
    min-width: 210px;
    padding: 5px;
    border-radius: 9px;
    background: var(--bg-surface);
    border: 1px solid var(--border-strong);
    box-shadow:
      0 16px 40px rgba(0, 0, 0, 0.35),
      0 2px 8px rgba(0, 0, 0, 0.2);
    display: flex;
    flex-direction: column;
    gap: 1px;
    user-select: none;
  }

  .ctx-item {
    height: 30px;
    padding: 0 10px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 450;
    display: flex;
    align-items: center;
    gap: 10px;
    text-align: left;
    cursor: pointer;
    white-space: nowrap;
  }

  .ctx-item:hover:not(:disabled) {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .ctx-item:disabled {
    opacity: 0.38;
    cursor: not-allowed;
  }

  .ctx-item.danger {
    color: var(--status-red);
  }

  .ctx-item.danger .ctx-ico {
    color: var(--status-red);
  }

  .ctx-item.danger:hover:not(:disabled) {
    background: color-mix(in srgb, var(--status-red) 14%, transparent);
    color: var(--status-red);
  }

  .ctx-ico {
    width: 14px;
    height: 14px;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .ctx-sep {
    height: 1px;
    margin: 4px 6px;
    background: var(--border-subtle);
  }
</style>
