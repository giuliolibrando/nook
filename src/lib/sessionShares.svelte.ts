import { listSessionShares, onSessionShare, setViewerAccess, startSessionShare, stopSessionShare } from "./api";
import { store } from "./stores.svelte";
import type { AppTab, SessionShare, SessionViewer, ViewerAccess } from "./types";

/** Someone who waits to watch a session of this window. */
export interface ViewerRequest {
  share: SessionShare;
  viewer: SessionViewer;
  title: string;
}

/** The terminals that other people watch in their browsers. */
class SessionShares {
  private bySession = $state<Record<string, SessionShare>>({});
  /** The terminal whose sharing is set up in the dialog. */
  dialogTabId = $state<string | null>(null);

  /** Those of this window only, so that each is asked about once. */
  readonly requests: ViewerRequest[] = $derived(
    store.sessionTabs().flatMap((tab) => {
      const share = this.of(tab);
      if (!share) return [];
      return share.viewers.filter((v) => !v.allowed).map((viewer) => ({ share, viewer, title: tab.title }));
    }),
  );

  of(tab: Pick<AppTab, "sessionId">): SessionShare | undefined {
    return tab.sessionId ? this.bySession[tab.sessionId] : undefined;
  }

  take(share: SessionShare): void {
    if (share.ended) delete this.bySession[share.session_id];
    else this.bySession[share.session_id] = share;
  }

  async listen(): Promise<() => void> {
    const stop = await onSessionShare((share) => this.take(share));
    // Shared before this window opened.
    for (const share of await listSessionShares()) this.take(share);
    return stop;
  }

  async start(tab: AppTab, options: { address: string; encrypted: boolean; withHistory: boolean }): Promise<void> {
    if (!tab.sessionId) return;
    const { address, encrypted, withHistory } = options;
    const screen = withHistory ? null : store.terminalScreen(tab.id);
    // What it returns also comes as an event, maybe with viewers already.
    await startSessionShare(tab.sessionId, { title: tab.title, address, encrypted, screen });
  }

  stop(share: SessionShare): Promise<void> {
    return this.settle(stopSessionShare(share.session_id));
  }

  setAccess(share: SessionShare, viewer: SessionViewer, access: ViewerAccess): Promise<void> {
    return this.settle(setViewerAccess(share.session_id, viewer.id, access));
  }

  private async settle(action: Promise<void>): Promise<void> {
    try {
      await action;
    } catch (err) {
      store.showToast(err instanceof Error ? err.message : String(err), "error");
    }
  }
}

export const sessionShares = new SessionShares();
