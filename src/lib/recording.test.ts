import { describe, expect, it, vi } from "vitest";
import { readRecording, shellIntegration, toCommandList, toJsonLines, toMarkdown } from "./recording";

const HEADER = { version: 2, width: 60, height: 10, timestamp: 1_700_000_000, title: "web" };
const cast = (...events: [number, string, string][]): string =>
  [HEADER, ...events].map((line) => JSON.stringify(line)).join("\n");

describe("the commands of a recording", () => {
  it("are found after the prompt when the shell does not mark them", async () => {
    const recording = await readRecording(
      cast(
        [0, "o", "Welcome\r\nme@web:~$ "],
        [1, "i", ""],
        [1, "o", "l"],
        [1.1, "o", "z\b \bs /tmp"],
        [1.5, "i", "\r"],
        [1.6, "o", "\r\n\x1b[32ma\x1b[0m\r\nb\r\nme@web:~$ "],
        // Listing the possible names moves the prompt.
        [3, "i", ""],
        [3, "o", "sudo ca\r\ncal cat\r\nme@web:~$ sudo cat x"],
        [4, "i", "\r"],
        [4, "o", "\r\n[sudo] password for me: "],
        [5, "i", ""],
        [6, "i", "\r"],
        [6.5, "o", "\r\n10%\r50%\r100%\r\nme@web:~$ "],
        [8, "i", ""],
        [8, "i", "\r"],
        [8, "o", "\r\nme@web:~$ "],
      ),
    );
    expect(recording.commands.map((c) => [c.command, c.output, c.at, c.exitCode])).toEqual([
      ["ls /tmp", "a\nb", 1.5, null],
      ["sudo cat x", "[sudo] password for me:\n100%", 4, null],
    ]);
    expect(recording.commands[0].duration).toBeCloseTo(0.1);
  });

  it("include the first, whose prompt was on the screen before", async () => {
    const recording = await readRecording(
      cast(
        [1, "i", ""],
        [1, "o", "echo one"],
        [1.5, "i", "\r"],
        [1.6, "o", "\r\none\r\nme@web:~$ "],
        [3, "i", ""],
        [3, "o", "pwd"],
        [4, "i", "\r"],
        [4, "o", "\r\n/home/me\r\nme@web:~$ "],
      ),
    );
    expect(recording.commands.map((c) => [c.command, c.output])).toEqual([
      ["echo one", "one"],
      ["pwd", "/home/me"],
    ]);
  });

  it("are not answers to a question, nor what is typed in a full-screen program", async () => {
    const recording = await readRecording(
      cast(
        [0, "o", "sw1# "],
        [1, "i", ""],
        [1, "i", "\r"],
        [1, "o", "reload\r\nContinue? [y/n] "],
        [2, "i", ""],
        [2, "o", "y"],
        [2, "i", "\r"],
        [2, "o", "\r\nok\r\nsw1# "],
        [3, "i", ""],
        [3, "o", "vi a"],
        [3, "i", "\r"],
        [3, "o", "\r\n\x1b[?1049h\x1b[H> "],
        [4, "i", ""],
        [4, "o", "text"],
        [4, "i", "\r"],
        [4, "o", "\r\n> \x1b[?1049l"],
        [5, "o", "sw1# "],
      ),
    );
    expect(recording.commands.map((c) => [c.command, c.output])).toEqual([
      ["reload", "Continue? [y/n] y\nok"],
      ["vi a", ""],
    ]);
  });

  it("are exact when the shell marks them, wherever the output is cut", async () => {
    const stream =
      "\x1b]133;D;0\x07\x1b]133;A\x07$ \x1b]133;B\x07for i in 1; do\r\n> false; done\r\n\x1b]133;C\x07" +
      "$ not a prompt\r\n\x1b]133;D;1\x07\x1b]7;file://web/srv\x07\x1b]133;A\x07$ \x1b]133;B\x07";
    for (const size of [1, 7, 1000]) {
      const pieces = stream.match(new RegExp(`[^]{1,${size}}`, "g"))!;
      const recording = await readRecording(
        cast([0, "i", ""], [0, "i", "\r"], ...pieces.map((p, n): [number, string, string] => [n, "o", p])),
      );
      expect(recording.commands.map((c) => [c.command, c.output, c.exitCode])).toEqual([
        ["for i in 1; do\n> false; done", "$ not a prompt", 1],
      ]);
    }
  });

  it("are found without a wait for each, also in a long session", async () => {
    const events: [number, string, string][] = [[0, "o", "$ "]];
    for (let n = 1; n <= 1500; n += 1) {
      events.push([n, "i", ""], [n, "o", `echo ${n}`], [n, "i", "\r"], [n, "o", `\r\n${n}\r\n$ `]);
    }
    const timers = vi.spyOn(globalThis, "setTimeout");
    const { commands } = await readRecording(cast(...events));
    expect(timers.mock.calls.length).toBeLessThan(100);
    timers.mockRestore();
    expect(commands).toHaveLength(1500);
    expect(commands[1499]).toMatchObject({ command: "echo 1500", output: "1500" });
  });

  it("can be saved for other programs", async () => {
    const recording = await readRecording(
      cast(
        [0, "o", "\x1b]7;file://web/srv\x07\x1b]133;A\x07$ \x1b]133;B\x07cat a\r\n\x1b]133;C\x07```\r\n"],
        [2, "o", "\x1b]133;D;3\x07"],
      ),
    );
    expect(toCommandList(recording)).toBe("cat a\n");
    expect(JSON.parse(toJsonLines(recording))).toEqual({
      time: "2023-11-14T22:13:20.000Z",
      session: "web",
      command: "cat a",
      exit_code: 3,
      duration_seconds: 2,
      folder: "/srv",
      output: "```",
    });
    expect(toMarkdown(recording)).toContain("/srv · 2.0 s · exit 3\n\n````sh\ncat a\n````\n\n````text\n```\n````");
  });

  it("are marked by one line that is not a command of its own", () => {
    expect(shellIntegration()).toMatch(/^ eval "\$\(echo [\w+/=]+ \| base64 -d\)"\r$/);
  });

  it("do not include that line, also when only its end was recorded", async () => {
    const line = shellIntegration().trim();
    for (const seen of [line, line.slice(60)]) {
      const { commands } = await readRecording(
        cast([0, "o", "$ "], [1, "i", ""], [1, "o", seen], [1, "i", "\r"], [2, "o", "\r\n$ "], [3, "i", ""], [3, "o", "ls"], [3, "i", "\r"], [4, "o", "\r\na\r\n$ "]),
      );
      expect(commands.map((c) => c.command)).toEqual(["ls"]);
    }
  });

  it("are marked by a line that removes itself from the screen, when all of it is there", () => {
    const script = (rows: number): string =>
      atob(/echo ([\w+/=]+)/.exec(shellIntegration({ column: 8, cols: 80, rows }))![1]);
    const length = shellIntegration({ column: 8, cols: 80, rows: 40 }).length - 1;
    expect(script(40)).toContain(`\\033[${Math.floor((8 + length) / 80) + 1}A\\033[J`);
    expect(script(10)).not.toContain("033[J");
  });
});
