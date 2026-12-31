/** Moving to the start of a line is how Windows may begin one. */
const TO_LINE = /\x1b\[\d*(?:;1)?H/g;
/** Colors, titles and other movements. Windows puts some before the first message. */
const ESCAPES = /\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[()][0-9A-B]|[=>78])/g;

/** Why `ssh` could not open a session, from what it printed. Its messages are always in English. */
export type SshFailure =
  | { kind: "login"; user: string; host: string; takesPassword: boolean }
  | { kind: "refused" | "unreachable"; host: string; port: string }
  | { kind: "name"; host: string };

export function sshFailure(output: string): SshFailure | null {
  // The last message is the one that ended it.
  for (const line of output.replace(TO_LINE, "\n").replace(ESCAPES, "").split(/[\r\n]+/).reverse()) {
    const login = /^(\S+)@(\S+): Permission denied \(([^)]*)\)/.exec(line);
    if (login) {
      const [, user, host, methods] = login;
      return { kind: "login", user, host, takesPassword: /password|keyboard-interactive/.test(methods) };
    }
    const connect = /^ssh: connect to host (\S+) port (\d+): (.*)/.exec(line);
    if (connect) {
      const [, host, port, reason] = connect;
      return { kind: reason.includes("refused") ? "refused" : "unreachable", host, port };
    }
    const name = /^ssh: Could not resolve hostname ([^:\s]+)/.exec(line);
    if (name) return { kind: "name", host: name[1] };
  }
  return null;
}
