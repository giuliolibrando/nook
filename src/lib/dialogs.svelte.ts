/**
 * In-app confirmation and input dialogs.
 *
 * The macOS WebView used by Tauri never shows the native JavaScript dialogs: `confirm()` always
 * returns `false` and `prompt()` always returns `null` there. Every question to the user must go
 * through this module instead (`dialogs.test.ts` rejects any use of the native ones).
 */

export interface ConfirmOptions {
  title: string;
  message: string;
  /** Preformatted text shown below the message, such as the command about to run. */
  detail?: string;
  confirmLabel?: string;
  cancelLabel?: string;
  /** Styles the confirm button as destructive and focuses Cancel first. */
  danger?: boolean;
}

export interface InputField {
  name: string;
  label: string;
  initial?: string;
  /** Hides what is typed. */
  secret?: boolean;
}

export interface InputOptions {
  title: string;
  message?: string;
  fields: InputField[];
  confirmLabel?: string;
}

export type DialogRequest =
  | { id: number; kind: "confirm"; options: ConfirmOptions; resolve: (ok: boolean) => void }
  | {
      id: number;
      kind: "input";
      options: InputOptions;
      resolve: (values: Record<string, string> | null) => void;
    };

class DialogStore {
  private queue = $state<DialogRequest[]>([]);
  private nextId = 1;

  /** The dialog on screen, if any. Later requests wait for it to be answered. */
  get current(): DialogRequest | null {
    return this.queue[0] ?? null;
  }

  /** Asks a yes/no question. Resolves to `true` only when the user confirms. */
  confirm(options: ConfirmOptions): Promise<boolean> {
    return new Promise<boolean>((resolve) => {
      this.queue = [...this.queue, { id: this.nextId++, kind: "confirm", options, resolve }];
    });
  }

  /** Asks for one or more text values. Resolves to `null` when the user cancels. */
  input(options: InputOptions): Promise<Record<string, string> | null> {
    return new Promise((resolve) => {
      this.queue = [...this.queue, { id: this.nextId++, kind: "input", options, resolve }];
    });
  }

  /** Accepts the current dialog; `values` is used by input dialogs only. */
  accept(values: Record<string, string> = {}): void {
    const request = this.shift();
    if (request?.kind === "confirm") {
      request.resolve(true);
    } else {
      request?.resolve(values);
    }
  }

  cancel(): void {
    const request = this.shift();
    if (request?.kind === "confirm") {
      request.resolve(false);
    } else {
      request?.resolve(null);
    }
  }

  private shift(): DialogRequest | null {
    const [head, ...rest] = this.queue;
    this.queue = rest;
    return head ?? null;
  }
}

export const dialogs = new DialogStore();
