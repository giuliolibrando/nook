import { describe, expect, it } from "vitest";
import { remoteScriptCommand } from "./remoteScript";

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
});
