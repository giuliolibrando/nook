import type { HighlightRuleDto } from "./types";

export interface CompiledHighlightRule {
  regex: RegExp;
  prefix: string;
  suffix: string;
}

const ANSI_ESCAPE_RE = /\x1b(?:\[[0-9;?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\))/g;

function hexToAnsiFg(hex: string | null): string | null {
  if (!hex) return null;
  const clean = hex.trim().replace(/^#/, "");
  if (!/^[0-9a-fA-F]{6}$/.test(clean)) return null;
  const r = Number.parseInt(clean.slice(0, 2), 16);
  const g = Number.parseInt(clean.slice(2, 4), 16);
  const b = Number.parseInt(clean.slice(4, 6), 16);
  return `\x1b[38;2;${r};${g};${b}m`;
}

function hexToAnsiBg(hex: string | null): string | null {
  if (!hex) return null;
  const clean = hex.trim().replace(/^#/, "");
  if (!/^[0-9a-fA-F]{6}$/.test(clean)) return null;
  const r = Number.parseInt(clean.slice(0, 2), 16);
  const g = Number.parseInt(clean.slice(2, 4), 16);
  const b = Number.parseInt(clean.slice(4, 6), 16);
  return `\x1b[48;2;${r};${g};${b}m`;
}

function compilePattern(rawPattern: string): RegExp | null {
  let pattern = rawPattern.trim();
  if (!pattern) return null;
  let flags = "g";
  if (pattern.startsWith("(?i)")) {
    pattern = pattern.slice(4);
    flags = "gi";
  }
  try {
    return new RegExp(pattern, flags);
  } catch {
    return null;
  }
}

export function compileHighlightRules(
  builtinEnabled: boolean,
  customRules: HighlightRuleDto[],
): CompiledHighlightRule[] {
  const compiled: CompiledHighlightRule[] = [];

  if (builtinEnabled) {
    compiled.push(
      {
        regex: /\b(?:FATAL|CRITICAL)\b/g,
        prefix: "\x1b[1;38;2;248;113;113m",
        suffix: "\x1b[22;39m",
      },
      {
        regex: /\bERROR\b/g,
        prefix: "\x1b[38;2;241;92;92m",
        suffix: "\x1b[39m",
      },
      {
        regex: /\bWARN(?:ING)?\b/g,
        prefix: "\x1b[38;2;245;185;66m",
        suffix: "\x1b[39m",
      },
    );
  }

  for (const rule of customRules) {
    if (!rule.enabled) continue;
    const regex = compilePattern(rule.pattern);
    if (!regex) continue;
    const fg = hexToAnsiFg(rule.foreground_color);
    const bg = hexToAnsiBg(rule.background_color);
    if (!fg && !bg) continue;
    const prefix = `${fg ?? ""}${bg ?? ""}`;
    const suffix = `${fg ? "\x1b[39m" : ""}${bg ? "\x1b[49m" : ""}`;
    compiled.push({ regex, prefix, suffix });
  }

  return compiled;
}

/**
 * Applies compiled regex highlight rules to plain-text segments of a terminal chunk
 * without touching ANSI CSI/OSC control sequences.
 */
export function applyTerminalHighlights(
  chunk: string,
  rules: CompiledHighlightRule[],
): string {
  if (rules.length === 0 || !chunk) return chunk;

  return rules.reduce(applyRule, chunk);
}

/** The codes that an earlier rule added are left alone as well. */
function applyRule(chunk: string, rule: CompiledHighlightRule): string {
  let result = "";
  let lastIndex = 0;
  ANSI_ESCAPE_RE.lastIndex = 0;

  let match: RegExpExecArray | null;
  while ((match = ANSI_ESCAPE_RE.exec(chunk)) !== null) {
    if (match.index > lastIndex) {
      result += highlightPlainSegment(chunk.slice(lastIndex, match.index), rule);
    }
    result += match[0];
    lastIndex = match.index + match[0].length;
  }

  if (lastIndex < chunk.length) {
    result += highlightPlainSegment(chunk.slice(lastIndex), rule);
  }

  return result;
}

function highlightPlainSegment(segment: string, rule: CompiledHighlightRule): string {
  rule.regex.lastIndex = 0;
  return segment.replace(rule.regex, (m) => (m ? `${rule.prefix}${m}${rule.suffix}` : m));
}
