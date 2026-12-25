"use strict";
// The page of someone who watches a session. It only reads: nothing here sends what is typed.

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

function say(message) {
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
