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

/** The command that runs a script file in `cmd` or PowerShell, or `null` where Windows cannot. */
export function windowsScriptCommand(script: Pick<ScriptDto, "id" | "kind" | "path">): string | null {
  // Between double quotes, the only ones that both know, these characters keep a meaning.
  if (/["$`%\r\n]/.test(script.path)) return null;
  const path = `"${script.path}"`;
  if (script.kind === "python") return `py -3 ${path}`;
  switch (script.id.split(".").pop()?.toLowerCase()) {
    case "ps1":
      return `powershell -ExecutionPolicy Bypass -File ${path}`;
    case "rb":
      return `ruby ${path}`;
    case "pl":
      return `perl ${path}`;
    default:
      return null;
  }
}
