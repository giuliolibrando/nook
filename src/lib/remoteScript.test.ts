import { describe, expect, it } from "vitest";
import { remoteScriptCommand, windowsScriptCommand } from "./remoteScript";

const run = (id: string, kind: string, content = "body") =>
  remoteScriptCommand({ id, kind, content });

describe("scripts on a remote host", () => {
  it("starts each type with its own interpreter", () => {
    expect(run("a.sh", "bash")).toMatch(/^bash <</);
    expect(run("a.py", "python")).toMatch(/^python3 - <</);
    expect(run("a.rb", "script")).toMatch(/^ruby - <</);
    expect(run("a.PL", "script")).toMatch(/^perl - <</);
  });

  it("quotes a PowerShell script as one argument", () => {
    expect(run("a.ps1", "script", "Write-Host 'a'")).toBe(
      String.raw`pwsh -NoProfile -Command 'Write-Host '\''a'\'''`,
    );
  });

  it("sends the text as it is, with Unix line ends", () => {
    expect(run("a.rb", "script", "puts '$HOME'\r\nputs 2\r\n\r\n")).toBe(
      "ruby - <<'__NOOK_SCRIPT_EOF__'\nputs '$HOME'\nputs 2\n__NOOK_SCRIPT_EOF__",
    );
  });

  it("runs a local script on Windows", () => {
    const run = (id: string, kind: string, dir = "C:\\Users\\Mario Rossi\\") =>
      windowsScriptCommand({ id, kind, path: `${dir}${id}` });
    expect(run("a.py", "python")).toBe('py -3 "C:\\Users\\Mario Rossi\\a.py"');
    expect(run("a.ps1", "script")).toBe(
      'powershell -ExecutionPolicy Bypass -File "C:\\Users\\Mario Rossi\\a.ps1"',
    );
    expect(run("a.sh", "bash")).toBeNull();
    expect(run("a.py", "python", "C:\\$(calc)\\")).toBeNull();
  });
});
