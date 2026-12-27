<script lang="ts">
  import { onMount } from "svelte";
  import App from "./App.svelte";
  import LockScreen from "./components/LockScreen.svelte";
  import { isTauriRuntime } from "./lib/api";
  import { appLock } from "./lib/appLock.svelte";
  import { store } from "./lib/stores.svelte";

  // The app starts with the first unlock, and stays there behind the lock when it closes again.
  let started = $state(false);
  let known = $state(!isTauriRuntime());

  $effect(() => {
    if (known && !appLock.locked) started = true;
  });

  // A page in full screen is drawn over everything else, the lock too.
  $effect(() => {
    if (appLock.locked && document.fullscreenElement) void document.exitFullscreen().catch(() => undefined);
  });

  /** A file dropped on the lock would open in its place. */
  function refuseFiles(e: DragEvent): void {
    if (started && !appLock.locked) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "none";
  }

  /** Before anything else hears it: no key may reach what is behind the lock. */
  function guardKeys(e: KeyboardEvent): void {
    if (!appLock.locked) {
      appLock.noteActivity();
      return;
    }
    e.stopImmediatePropagation();
    if (e.key === "Escape") appLock.askingToQuit = false;
    const editing = (e.ctrlKey || e.metaKey) && "acvxz".includes(e.key.toLowerCase());
    if (!editing && (e.ctrlKey || e.metaKey || /^F\d+$/.test(e.key))) e.preventDefault();
  }

  const noteActivity = (): void => appLock.noteActivity();

  onMount(() => {
    let stop: (() => void) | undefined;
    window.addEventListener("keydown", guardKeys, true);
    window.addEventListener("dragover", refuseFiles, true);
    window.addEventListener("drop", refuseFiles, true);
    window.addEventListener("pointermove", noteActivity, true);
    window.addEventListener("pointerdown", noteActivity, true);
    window.addEventListener("wheel", noteActivity, { capture: true, passive: true });
    if (isTauriRuntime()) {
      void (async () => {
        try {
          stop = await appLock.start();
        } catch (err) {
          console.error("The lock could not be read", err);
        }
        // For the theme and the language of the lock.
        if (appLock.locked) await store.loadSettings();
        known = true;
      })();
    }
    return () => {
      stop?.();
      window.removeEventListener("keydown", guardKeys, true);
      window.removeEventListener("dragover", refuseFiles, true);
      window.removeEventListener("drop", refuseFiles, true);
      window.removeEventListener("pointermove", noteActivity, true);
      window.removeEventListener("pointerdown", noteActivity, true);
      window.removeEventListener("wheel", noteActivity, true);
    };
  });
</script>

{#if started}
  <div class={["app", appLock.locked && "hidden"]} inert={appLock.locked}><App /></div>
{/if}
{#if known && appLock.locked}
  <LockScreen />
{/if}

<style>
  .app {
    height: 100%;
  }

  /* Not `visibility`, which the panes set for themselves. */
  .hidden,
  .hidden :global(:fullscreen) {
    opacity: 0;
  }
</style>
