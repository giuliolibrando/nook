"use strict";
// The page of someone who watches a session, and types into it when its owner lets them.

const TEXTS = {
  en: {
    heading: "Watch a terminal",
    explain: "The owner of the session has to let you in. Tell them who you are.",
    name: "Your name",
    send: "Ask to Watch",
    waiting: "Waiting for the owner to let you in…",
    refused: "The owner did not let you in.",
    removed: "The owner ended your access.",
    ended: "The sharing has ended.",
    lost: "The connection was lost. Reload the page to ask again.",
    invalid: "This link is not valid. Ask for a new one.",
    full: "Too many people are watching. Try again later.",
    readOnly: "Read-only",
    canType: "You can type",
  },
  it: {
    heading: "Guarda un terminale",
    explain: "Chi ha aperto la sessione deve farti entrare. Digli chi sei.",
    name: "Il tuo nome",
    send: "Chiedi di guardare",
    waiting: "In attesa che ti facciano entrare…",
    refused: "Non ti hanno fatto entrare.",
    removed: "Il tuo accesso è stato chiuso.",
    ended: "La condivisione è finita.",
    lost: "La connessione è caduta. Ricarica la pagina per chiedere di nuovo.",
    invalid: "Questo link non è valido. Chiedine uno nuovo.",
    full: "Ci sono troppe persone che guardano. Riprova più tardi.",
    readOnly: "Sola lettura",
    canType: "Puoi scrivere",
  },
};
const language = navigator.language.toLowerCase().startsWith("it") ? "it" : "en";
const text = TEXTS[language];
document.documentElement.lang = language;

const $ = (id) => document.getElementById(id);
$("heading").textContent = text.heading;
$("explain").textContent = text.explain;
$("name").placeholder = text.name;
$("name").setAttribute("aria-label", text.name);
$("send").textContent = text.send;

// Out of the address bar and the history, but still there after a reload.
if (location.hash.length > 1) {
  sessionStorage.setItem("secret", location.hash.slice(1));
  history.replaceState(null, "", location.pathname);
}
// Another link opened in the same tab changes only what is after the "#".
addEventListener("hashchange", () => location.reload());
const secret = sessionStorage.getItem("secret");

let term = null;
/** Proves to the server who types. */
let key = "";
let canType = false;
let typed = "";
let sending = false;

/** Sends what was typed, one piece after the other so that nothing arrives out of order. */
async function type(data) {
  // The page got or lost the focus, which only matters to the owner's own terminal.
  if (!canType || data === "\x1b[I" || data === "\x1b[O") return;
  typed += data;
  if (sending) return;
  sending = true;
  try {
    while (typed && canType) {
      // Whole characters: some take two units.
      const piece = Array.from(typed).slice(0, 10000).join("");
      typed = typed.slice(piece.length);
      const answer = await fetch("/type", { method: "POST", headers: { "X-Key": key }, body: piece });
      if (!answer.ok) typed = "";
    }
  } catch {
    typed = "";
  }
  sending = false;
}

/** Programs ask the terminal questions, and the owner's terminal answers them already. */
function leaveQuestionsUnanswered() {
  const ignore = () => true;
  for (const id of [
    { final: "c" },
    { prefix: ">", final: "c" },
    { prefix: "=", final: "c" },
    { final: "n" },
    { prefix: "?", final: "n" },
    { intermediates: "$", final: "p" },
    { prefix: "?", intermediates: "$", final: "p" },
  ]) {
    term.parser.registerCsiHandler(id, ignore);
  }
  term.parser.registerDcsHandler({ intermediates: "$", final: "q" }, ignore);
  for (const id of [4, 10, 11, 12]) {
    term.parser.registerOscHandler(id, (data) => data.includes("?"));
  }
}

function say(message) {
  canType = false;
  if (term) term.options.disableStdin = true;
  $("ask").hidden = true;
  if (term) {
    $("state").textContent = message;
  } else {
    $("message").textContent = message;
    $("message").hidden = false;
  }
}

function size(data) {
  const [cols, rows] = data.split("x").map(Number);
  return { cols: Math.max(cols, 2), rows: Math.max(rows, 1) };
}

/** Makes the text as large as lets the whole terminal be seen, within what can be read. */
function fit() {
  const screen = document.querySelector(".xterm-screen");
  if (!screen?.clientWidth || !screen.clientHeight) return;
  const main = document.querySelector("main");
  // Without the padding and the scroll bar.
  const scale = Math.min((main.clientWidth - 32) / screen.clientWidth, (main.clientHeight - 20) / screen.clientHeight);
  term.options.fontSize = Math.max(6, Math.min(16, Math.floor(term.options.fontSize * scale * 2) / 2));
}
addEventListener("resize", () => term && fit());

function open(data) {
  if (term) {
    term.reset();
    term.resize(size(data).cols, size(data).rows);
    requestAnimationFrame(fit);
    return;
  }
  term = new Terminal({
    ...size(data),
    disableStdin: true,
    scrollback: 5000,
    fontSize: 13,
    theme: { background: "#121214", foreground: "#ececef" },
  });
  $("message").hidden = true;
  document.querySelector("header").hidden = false;
  $("state").textContent = text.readOnly;
  leaveQuestionsUnanswered();
  term.onData((data) => void type(data));
  term.open($("terminal"));
  requestAnimationFrame(fit);
}

/** Handles one line from the server; true when it is the last. */
function handle(line) {
  const data = line.slice(1);
  switch (line[0]) {
    case "w":
      say(text.waiting);
      break;
    case "t":
      $("title").textContent = JSON.parse(data);
      document.title = `${JSON.parse(data)} – Nook`;
      break;
    case "s":
      open(data);
      break;
    case "r":
      term.resize(size(data).cols, size(data).rows);
      requestAnimationFrame(fit);
      break;
    case "o":
      term.write(Uint8Array.from(atob(data), (c) => c.charCodeAt(0)));
      break;
    case "v":
      key = data;
      break;
    case "i":
      canType = data === "1";
      typed = "";
      term.options.disableStdin = !canType;
      $("state").textContent = canType ? text.canType : text.readOnly;
      if (canType) term.focus();
      break;
    case "n":
      say(text.refused);
      return true;
    case "k":
      say(text.removed);
      return true;
    case "e":
      say(text.ended);
      return true;
  }
  return false;
}

async function watch(name) {
  const answer = await fetch("/watch", {
    headers: { "X-Secret": secret, "X-Name": encodeURIComponent(name) },
  });
  if (!answer.ok) {
    say(answer.status === 403 ? text.invalid : text.full);
    return;
  }
  const reader = answer.body.pipeThrough(new TextDecoderStream()).getReader();
  let rest = "";
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    const lines = (rest + value).split("\n");
    rest = lines.pop();
    for (const line of lines) if (handle(line)) return;
  }
  say(text.lost);
}

if (secret) {
  $("ask").hidden = false;
  $("name").focus();
} else {
  say(text.invalid);
}
$("ask").addEventListener("submit", (event) => {
  event.preventDefault();
  const name = $("name").value.trim();
  if (name) watch(name).catch(() => say(text.lost));
});
