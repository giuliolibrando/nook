import type { ScriptDto } from "./types";

const MARKER = "__NOOK_SCRIPT_EOF__";

/** The command that runs a script in the shell of a remote host, where its file does not exist. */
export function remoteScriptCommand(script: Pick<ScriptDto, "id" | "kind" | "content">): string {
  const body = script.content.replace(/\r\n/g, "\n").trimEnd();
  const text = `<<'${MARKER}'\n${body}\n${MARKER}`;
  if (script.kind === "python") return `python3 - ${text}`;
  switch (script.id.split(".").pop()?.toLowerCase()) {
    case "rb":
      return `ruby - ${text}`;
    case "pl":
      return `perl - ${text}`;
    case "ps1":
      // From its standard input PowerShell reads line by line and breaks blocks: pass the whole text.
      return `pwsh -NoProfile -Command '${body.replaceAll("'", "'\\''")}'`;
    default:
      return `bash ${text}`;
  }
}
