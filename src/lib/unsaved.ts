import { tick } from "svelte";
import { dialogs } from "./dialogs.svelte";
import { tr } from "./i18n.svelte";

/** Asks before losing what was typed in something called `name`. */
export function confirmDiscard(name: string): Promise<boolean> {
  return dialogs.confirm({
    title: tr("Discard unsaved changes?"),
    message: tr("The changes to \"{name}\" have not been saved.", { name }),
    confirmLabel: tr("Discard"),
    cancelLabel: tr("Keep Editing"),
    danger: true,
  });
}

/** Knows whether a form still says what it said when it opened. */
export class FormGuard {
  private before: string | null = null;
  private form = 0;

  /** `state` gives everything that the user can change in the form. */
  constructor(private readonly state: () => unknown) {}

  /** The form is closed, or not filled in yet: there is nothing to lose. */
  stop(): void {
    this.form += 1;
    this.before = null;
  }

  /** The form has been filled in: from now on, what changes is the user's. */
  start(): void {
    this.stop();
    const mine = this.form;
    // After the fields have settled.
    void tick().then(() => {
      if (mine === this.form) this.before = JSON.stringify(this.state());
    });
  }

  get changed(): boolean {
    return this.before !== null && JSON.stringify(this.state()) !== this.before;
  }

  /** Closes the form for Escape, asking first when something would be lost. */
  async leave(name: string, close: () => void): Promise<void> {
    const mine = this.form;
    if (this.changed && !(await confirmDiscard(name))) return;
    // It may have been closed or opened again meanwhile.
    if (mine === this.form) close();
  }
}
