import { Terminal } from "@xterm/xterm";
import { useCharWidths } from "./charWidths";
import { RemoteFolder } from "./remoteFolder";

/** A command found in the recording of a session. */
export interface RecordedCommand {
  command: string;
  /** In seconds from the start of the recording. */
  at: number;
  /** In seconds. */
  duration: number | null;
  /** `null` when the shell does not tell. */
  exitCode: number | null;
  /** `null` when the shell does not tell. */
  folder: string | null;
  output: string;
}

export interface ReadRecording {
  title: string;
  startedAt: Date;
  duration: number;
  commands: RecordedCommand[];
}

type RecordedEvent = [at: number, code: string, data: string];

/** What the shell integration sends (OSC 133): prompt, end of prompt, output, end with exit code. */
const MARK = /\x1b\]133;([ABCD])([^\x07\x1b]*)(?:\x07|\x1b\\)/g;
/** The start of a mark, at the end of a piece of output. */
const CUT_MARK = /\x1b(?:\](?:1(?:3(?:3(?:;[^\x07\x1b]*\x1b?)?)?)?)?)?$/;
/** How the prompts of shells, databases and network devices end or begin. A question does neither. */
const PROMPT = /[$#%>❯➜➤λ»›✗]\s*$|^\s*[❯➜➤λ]/u;
/** Of the output of one command; the first go when there are more. */
const MAX_LINES = 50_000;
/** Characters read before the window gets a turn. */
const MAX_WAITING = 1_000_000;

/** A terminal that nobody sees, to read what the output leaves on the screen. */
class Screen {
  readonly term: Terminal;
  constructor(cols: number, rows: number, scrollback = 1000) {
    this.term = new Terminal({ cols, rows, scrollback, allowProposedApi: true });
    useCharWidths(this.term);
  }

  private pending: string[] = [];

  write(data: string): void {
    this.pending.push(data);
  }

  /** Waits until all that was written is on the screen. */
  async settled(): Promise<void> {
    const data = this.pending.join("");
    this.pending = [];
    if (!data) return;
    // The public way waits for a timer each time, which adds up over thousands of commands.
    const { _core: core } = this.term as unknown as { _core?: { writeSync?: (data: string) => void } };
    if (core?.writeSync) core.writeSync(data);
    else await new Promise<void>((done) => this.term.write(data, done));
  }

  /** The line the cursor is on, whole when it takes several rows. */
  line(upToCursor = false): string {
    const buffer = this.term.buffer.active;
    const cursor = buffer.baseY + buffer.cursorY;
    let first = cursor;
    while (first > 0 && buffer.getLine(first)?.isWrapped) first -= 1;
    let last = cursor;
    if (!upToCursor) while (buffer.getLine(last + 1)?.isWrapped) last += 1;
    let text = "";
    for (let row = first; row <= last; row += 1) {
      const end = upToCursor && row === cursor ? buffer.cursorX : undefined;
      text += buffer.getLine(row)?.translateToString(row === last && !upToCursor, 0, end) ?? "";
    }
    return text;
  }

  text(): string {
    const buffer = this.term.buffer.normal;
    const lines: string[] = [];
    for (let row = 0; row < buffer.length; row += 1) {
      const line = buffer.getLine(row);
      if (!line) continue;
      const wraps = buffer.getLine(row + 1)?.isWrapped ?? false;
      const text = line.translateToString(!wraps);
      if (line.isWrapped && lines.length > 0) lines[lines.length - 1] += text;
      else lines.push(text);
    }
    return lines.map((line) => line.trimEnd()).join("\n").trimEnd();
  }

  get isFullScreen(): boolean {
    return this.term.buffer.active.type === "alternate";
  }
}

/** What is typed after a prompt, without what zsh may show at the right end of the row. */
function typedText(line: string, prompt: string, cols: number): string {
  const typed = line.slice(prompt.length);
  return (line.length >= cols - 2 ? typed.replace(/\s{4,}\S.*$/, "") : typed).trim();
}

function parse(text: string): { header: Record<string, unknown>; events: RecordedEvent[] } {
  const [first, ...rest] = text.split("\n");
  const header = JSON.parse(first) as Record<string, unknown>;
  const events: RecordedEvent[] = [];
  for (const line of rest) {
    try {
      const event: unknown = JSON.parse(line);
      if (Array.isArray(event) && typeof event[0] === "number" && typeof event[2] === "string") {
        events.push(event as RecordedEvent);
      }
    } catch {
      // The last line of a session that was cut short.
    }
  }
  return { header, events };
}

/**
 * Finds the commands of a session and what each printed. Where the shell marks them they are exact.
 * Elsewhere, a command is what stands on the screen after a prompt when the user presses Enter.
 */
export async function readRecording(text: string): Promise<ReadRecording> {
  const { header, events } = parse(text);
  let cols = Number(header.width) || 80;
  const screen = new Screen(cols, Number(header.height) || 24);
  const folder = new RemoteFolder();
  screen.term.onTitleChange((title) => folder.onTitle(title));
  screen.term.parser.registerOscHandler(7, (uri) => {
    folder.onReport(uri);
    return true;
  });

  const commands: RecordedCommand[] = [];
  let raw: string[] = [];
  let current = null as { command: RecordedCommand; prompt: string; marked: boolean } | null;
  let lastOutput = 0;
  let waiting = 0;
  /** Where the user began to type, and whether they have pressed Enter since. */
  let typed = null as { prompt: string; at: number; entered: boolean; outputBefore: number; rawBefore: number } | null;
  /** The prompt that the shell marked. */
  let marked: string | null = null;

  const begin = (command: string, prompt: string, at: number, isMarked: boolean): void => {
    current = {
      command: { command, at, duration: null, exitCode: null, folder: folder.shown, output: "" },
      prompt,
      marked: isMarked,
    };
    raw = [];
  };
  const end = async (at: number, exitCode: number | null, pieces = raw): Promise<void> => {
    if (!current) return;
    const { command, prompt, marked: isMarked } = current;
    current = null;
    const out = new Screen(cols, 200, MAX_LINES);
    out.write(pieces.join(""));
    await out.settled();
    let output = out.text();
    if (!isMarked) {
      // The next prompt is at its end.
      const cut = output.lastIndexOf("\n") + 1;
      const last = output.slice(cut);
      if (last && (last.trim() === prompt.trim() || PROMPT.test(last))) output = output.slice(0, cut).trimEnd();
    }
    out.term.dispose();
    commands.push({ ...command, duration: Math.max(0, at - command.at), exitCode, output });
  };
  const show = (data: string): void => {
    screen.write(data);
    if (current) raw.push(data);
  };

  let carry = "";
  for (const [at, code, data] of events) {
    if (code === "r") {
      const [width, height] = data.split("x").map(Number);
      if (width > 0 && height > 0) {
        await screen.settled();
        cols = width;
        screen.term.resize(width, height);
      }
    } else if (code === "i" && data === "") {
      await screen.settled();
      if (!typed?.entered && !screen.isFullScreen) {
        const prompt = screen.line(true);
        typed = { prompt, at, entered: false, outputBefore: lastOutput, rawBefore: raw.length };
      }
    } else if (code === "i" && data === "\r") {
      if (typed) typed = { ...typed, at, entered: true };
    } else if (code === "o") {
      let rest = carry + data;
      carry = CUT_MARK.exec(rest)?.[0] ?? "";
      rest = rest.slice(0, rest.length - carry.length);
      while (rest) {
        MARK.lastIndex = 0;
        const mark = MARK.exec(rest);
        const isTyped = typed?.entered && marked === null;
        const lineEnd = isTyped ? rest.search(/\r?\n/) : -1;
        if (lineEnd >= 0 && (!mark || lineEnd < mark.index)) {
          // The command as it stands when its line ends.
          show(rest.slice(0, lineEnd));
          await screen.settled();
          const { prompt, at: sentAt, outputBefore, rawBefore } = typed!;
          const line = screen.line();
          // The prompt of the first command was on the screen before the recording began.
          const isFirst = !prompt && outputBefore === 0;
          const isCommand =
            (isFirst || (PROMPT.test(prompt) && line.startsWith(prompt.trimEnd()))) && !screen.isFullScreen;
          const command = isCommand ? typedText(line, prompt, cols) : "";
          typed = null;
          if (isCommand) {
            await end(outputBefore, null, raw.slice(0, rawBefore));
            if (command) begin(command, prompt, sentAt, false);
          }
          const newline = /^\r?\n/.exec(rest.slice(lineEnd))![0];
          if (command) screen.write(newline);
          else show(newline);
          rest = rest.slice(lineEnd + newline.length);
          continue;
        }
        show(mark ? rest.slice(0, mark.index) : rest);
        if (!mark) break;
        rest = rest.slice(mark.index + mark[0].length);
        if (mark[1] === "D") {
          const exit = /^;(\d+)/.exec(mark[2]);
          if (current?.marked) await end(at, exit ? Number(exit[1]) : null);
        } else if (mark[1] === "A") {
          if (current) await end(at, null);
          marked = null;
        } else if (mark[1] === "B") {
          await screen.settled();
          marked = screen.line(true);
        } else if (marked !== null) {
          await screen.settled();
          // The shell has already gone to the next row.
          const command = lastTyped(screen, marked, cols);
          if (command) begin(command, marked, at, true);
          marked = null;
          typed = null;
        }
      }
      lastOutput = at;
      waiting += data.length;
      if (waiting > MAX_WAITING) {
        waiting = 0;
        await screen.settled();
        // Lets the window respond.
        await new Promise((next) => setTimeout(next));
      }
    }
  }
  if (carry) show(carry);
  const duration = events.at(-1)?.[0] ?? 0;
  await end(duration, null);
  screen.term.dispose();
  return {
    title: typeof header.title === "string" ? header.title : "",
    startedAt: new Date((Number(header.timestamp) || 0) * 1000),
    duration,
    commands: commands.filter((c) => !isShellIntegration(c.command)),
  };
}

/** The command between a marked prompt and the cursor, which may take several lines. */
function lastTyped(screen: Screen, prompt: string, cols: number): string {
  const buffer = screen.term.buffer.active;
  const cursor = buffer.baseY + buffer.cursorY;
  const lines: string[] = [];
  let row = buffer.cursorX === 0 ? cursor - 1 : cursor;
  const start = prompt.trimEnd();
  for (; row >= 0 && lines.length < 200; row -= 1) {
    let text = buffer.getLine(row)?.translateToString(true) ?? "";
    while (row > 0 && buffer.getLine(row)?.isWrapped) {
      row -= 1;
      text = (buffer.getLine(row)?.translateToString(false) ?? "") + text;
    }
    if (text.startsWith(start)) {
      lines.unshift(typedText(text, prompt, cols));
      return lines.join("\n").trim();
    }
    lines.unshift(text);
  }
  return "";
}

/** `date` in the time of this computer, such as `2026-12-25 18:04:05`. */
function stamp(date: Date): string {
  const two = (n: number): string => String(n).padStart(2, "0");
  const day = `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}`;
  return `${day} ${two(date.getHours())}:${two(date.getMinutes())}:${two(date.getSeconds())}`;
}

export const startOf = (recording: ReadRecording, command: RecordedCommand): Date =>
  new Date(recording.startedAt.getTime() + command.at * 1000);

export function toCommandList(recording: ReadRecording): string {
  return recording.commands.map((c) => `${c.command}\n`).join("");
}

/** One JSON object on each line, for `jq` and other programs. */
export function toJsonLines(recording: ReadRecording): string {
  return recording.commands
    .map((c) => {
      const line = {
        time: startOf(recording, c).toISOString(),
        session: recording.title,
        command: c.command,
        exit_code: c.exitCode,
        duration_seconds: c.duration === null ? null : Math.round(c.duration * 1000) / 1000,
        folder: c.folder,
        output: c.output,
      };
      return `${JSON.stringify(line)}\n`;
    })
    .join("");
}

export function toMarkdown(recording: ReadRecording): string {
  const parts = [`# ${recording.title}\n\n${stamp(recording.startedAt)}\n`];
  for (const c of recording.commands) {
    const text = `${c.command}\n${c.output}`;
    // Longer than any in the text, which would end the block.
    const longest = Math.max(2, ...(text.match(/`+/g) ?? []).map((run) => run.length));
    const fence = "`".repeat(longest + 1);
    const facts = [stamp(startOf(recording, c))];
    if (c.folder) facts.push(c.folder);
    if (c.duration !== null) facts.push(`${c.duration.toFixed(1)} s`);
    if (c.exitCode !== null) facts.push(`exit ${c.exitCode}`);
    parts.push(`${facts.join(" · ")}\n\n${fence}sh\n${c.command}\n${fence}\n`);
    if (c.output) parts.push(`${fence}text\n${c.output}\n${fence}\n`);
  }
  return parts.join("\n");
}

const INTEGRATION = String.raw`
if [ -n "$BASH_VERSION" ]; then
__nook_a() { local r=$?; printf '\033]133;D;%s\007' "$r"; return $r; }
__nook_b() { case $PS1 in *'133;B'*) ;; *) PS1='\[\e]133;A\a\]'$PS1'\[\e]133;B\a\]';; esac; }
case $PROMPT_COMMAND in *__nook_a*) ;; *) PROMPT_COMMAND="__nook_a
$PROMPT_COMMAND
__nook_b"; PS0='\e]133;C\a'$PS0;; esac
elif [ -n "$ZSH_VERSION" ]; then
__nook_a() { local r=$?; printf '\033]133;D;%s\007' "$r"; return $r; }
__nook_b() { case $PS1 in *'133;B'*) ;; *) PS1=$'%{\e]133;A\a%}'$PS1$'%{\e]133;B\a%}';; esac; }
__nook_c() { printf '\033]133;C\007'; }
case "$precmd_functions" in *__nook_a*) ;; *)
eval 'precmd_functions=(__nook_a $precmd_functions __nook_b); preexec_functions+=(__nook_c)';; esac
fi
`;

/** Where the cursor of a terminal is, and the size of the terminal. */
export interface TerminalPlace {
  column: number;
  cols: number;
  rows: number;
}

/**
 * The line that makes the bash or zsh of a terminal mark its commands, until it ends. It writes no
 * file, and the space before it keeps it out of the history of most shells. From the `place` of the
 * prompt it knows how many rows it takes, and removes them from the screen.
 */
export function shellIntegration(place?: TerminalPlace): string {
  const line = (up: number): string => {
    // Two digits, so that the length does not depend on the number.
    const clear = `\nprintf '\\033[${String(up).padStart(2, "0")}A\\033[J'`;
    return ` eval "$(echo ${btoa(INTEGRATION.trim() + (up ? clear : ""))} | base64 -d)"`;
  };
  if (!place) return `${line(0)}\r`;
  const up = Math.floor((place.column + line(1).length) / place.cols) + 1;
  // What is above the screen can no longer be removed.
  return `${line(up < Math.min(place.rows, 100) ? up : 0)}\r`;
}

/** Whether a command is that line, or what is left of it when the recording began after its prompt. */
function isShellIntegration(command: string): boolean {
  const pieces = btoa(INTEGRATION.trim()).match(/.{24}/g) ?? [];
  return command.length > 200 && pieces.some((piece) => command.includes(piece));
}
