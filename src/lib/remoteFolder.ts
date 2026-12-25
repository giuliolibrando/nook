/**
 * Finds out in which folder of its server a shell is, from what the shell tells the terminal: many
 * send their folder with OSC 7, and most Linux systems put `user@host: folder` in the title.
 */
export class RemoteFolder {
  /** The first host to give its name, which is the server the terminal logged in to. */
  private server: string | null = null;
  private folder: string | null = null;

  private set(host: string, folder: string): void {
    const name = host.toLowerCase().split(".")[0];
    this.server ??= name;
    // After an `ssh` to another host, its folders are not on the server.
    this.folder = name === this.server ? folder : null;
  }

  onTitle(title: string): void {
    const found = /^[^@\s:]+@([^:\s]+):\s*(~(?:\/.*)?|\/.*)$/.exec(title.trim());
    if (found) this.set(found[1], found[2]);
  }

  /** `file://host/folder`, as OSC 7 gives it. */
  onReport(uri: string): void {
    const found = /^file:\/\/([^/]*)(\/.*)$/.exec(uri);
    if (!found) return;
    try {
      this.set(found[1] || this.server || "", decodeURIComponent(found[2]));
    } catch {
      // Not a valid address.
    }
  }

  reset(): void {
    this.server = null;
    this.folder = null;
  }

  /** As the shell shows it. */
  get shown(): string | null {
    return this.folder;
  }

  /** As `sftp` takes it, which starts in the home folder and does not know `~`. */
  get sftpPath(): string | null {
    if (this.folder === "~") return ".";
    return this.folder?.replace(/^~\//, "./") ?? null;
  }
}
