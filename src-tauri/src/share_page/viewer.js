// The page of someone who watches a session, and types into it when its owner lets them.
import { useCharWidths } from "/charWidths.js";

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
  de: {
    heading: "Ein Terminal ansehen",
    explain: "Wer die Sitzung geöffnet hat, muss Sie einlassen. Sagen Sie, wer Sie sind.",
    name: "Ihr Name",
    send: "Ansehen anfragen",
    waiting: "Warten, bis Sie eingelassen werden…",
    refused: "Sie wurden nicht eingelassen.",
    removed: "Ihr Zugriff wurde beendet.",
    ended: "Das Teilen ist beendet.",
    lost: "Die Verbindung wurde unterbrochen. Laden Sie die Seite neu, um erneut anzufragen.",
    invalid: "Dieser Link ist nicht gültig. Bitten Sie um einen neuen.",
    full: "Es sehen zu viele Personen zu. Versuchen Sie es später erneut.",
    readOnly: "Nur Lesen",
    canType: "Sie können tippen",
  },
  es: {
    heading: "Ver un terminal",
    explain: "Quien abrió la sesión tiene que dejarte entrar. Dile quién eres.",
    name: "Tu nombre",
    send: "Pedir ver",
    waiting: "Esperando a que te dejen entrar…",
    refused: "No te han dejado entrar.",
    removed: "Han cerrado tu acceso.",
    ended: "Se ha dejado de compartir.",
    lost: "Se perdió la conexión. Recarga la página para pedirlo de nuevo.",
    invalid: "Este enlace no es válido. Pide uno nuevo.",
    full: "Hay demasiadas personas mirando. Inténtalo más tarde.",
    readOnly: "Solo lectura",
    canType: "Puedes escribir",
  },
  fr: {
    heading: "Regarder un terminal",
    explain: "La personne qui a ouvert la session doit vous laisser entrer. Dites-lui qui vous êtes.",
    name: "Votre nom",
    send: "Demander à regarder",
    waiting: "En attente de l'autorisation d'entrer…",
    refused: "On ne vous a pas laissé entrer.",
    removed: "Votre accès a été fermé.",
    ended: "Le partage est terminé.",
    lost: "La connexion a été perdue. Rechargez la page pour redemander.",
    invalid: "Ce lien n'est pas valide. Demandez-en un nouveau.",
    full: "Trop de personnes regardent. Réessayez plus tard.",
    readOnly: "Lecture seule",
    canType: "Vous pouvez écrire",
  },
  ru: {
    heading: "Просмотр терминала",
    explain: "Вас должен впустить тот, кто открыл сеанс. Напишите, кто вы.",
    name: "Ваше имя",
    send: "Попросить о просмотре",
    waiting: "Ожидание, пока вас впустят…",
    refused: "Вас не впустили.",
    removed: "Ваш доступ закрыт.",
    ended: "Общий доступ завершён.",
    lost: "Соединение потеряно. Перезагрузите страницу, чтобы попросить снова.",
    invalid: "Эта ссылка недействительна. Попросите новую.",
    full: "Слишком много зрителей. Попробуйте позже.",
    readOnly: "Только чтение",
    canType: "Вы можете печатать",
  },
  zh: {
    heading: "观看终端",
    explain: "会话的所有者必须允许您进入。请告诉对方您是谁。",
    name: "您的姓名",
    send: "请求观看",
    waiting: "正在等待所有者允许您进入…",
    refused: "所有者未允许您进入。",
    removed: "所有者已结束您的访问。",
    ended: "共享已结束。",
    lost: "连接已断开。请重新加载页面以再次请求。",
    invalid: "此链接无效。请索取新链接。",
    full: "观看人数过多。请稍后重试。",
    readOnly: "只读",
    canType: "您可以输入",
  },
  ja: {
    heading: "ターミナルを閲覧",
    explain: "セッションの所有者の許可が必要です。あなたがだれかを伝えてください。",
    name: "あなたの名前",
    send: "閲覧をリクエスト",
    waiting: "所有者の許可を待っています…",
    refused: "所有者が許可しませんでした。",
    removed: "所有者がアクセスを終了しました。",
    ended: "共有は終了しました。",
    lost: "接続が切れました。もう一度リクエストするにはページを再読み込みしてください。",
    invalid: "このリンクは無効です。新しいリンクをもらってください。",
    full: "閲覧者が多すぎます。後でもう一度試してください。",
    readOnly: "読み取り専用",
    canType: "入力できます",
  },
};
const preferred = navigator.language.toLowerCase().split("-")[0];
const language = Object.hasOwn(TEXTS, preferred) ? preferred : "en";
const text = TEXTS[language];
document.documentElement.lang = language === "zh" ? "zh-Hans" : language;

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
    allowProposedApi: true,
    disableStdin: true,
    scrollback: 5000,
    fontSize: 13,
    theme: { background: "#121214", foreground: "#ececef" },
  });
  $("message").hidden = true;
  document.querySelector("header").hidden = false;
  $("state").textContent = text.readOnly;
  useCharWidths(term);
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
