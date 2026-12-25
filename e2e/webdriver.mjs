// The little of the WebDriver protocol that the test of the app needs. WebKitWebDriver starts Nook
// itself, so nothing else has to be installed.

import { spawn } from "node:child_process";
import { setTimeout as sleep } from "node:timers/promises";

/** The key, as the protocol writes it. */
export const ENTER = "\uE007";

const ELEMENT = "element-6066-11e4-a52e-4f735466cecf";

async function call(url, method = "GET", body = undefined) {
  const response = await fetch(url, {
    method,
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: AbortSignal.timeout(60_000),
  });
  const { value } = await response.json();
  if (!response.ok) throw new Error(`${value?.error}: ${value?.message}`);
  return value;
}

/** Tries again until `check` gives something, as the page changes when it is ready. */
export async function until(what, check, timeout = 20_000) {
  const end = Date.now() + timeout;
  let last;
  while (Date.now() < end) {
    try {
      const found = await check();
      if (found) return found;
      last = undefined;
    } catch (error) {
      last = error;
    }
    await sleep(150);
  }
  throw new Error(`Waited in vain for ${what}${last ? `: ${last.message}` : ""}`);
}

/** Starts the driver with `env`, which the apps that it opens get too. */
export async function startDriver(port, env) {
  const driver = spawn("WebKitWebDriver", [`--port=${port}`], {
    env: { ...process.env, ...env, TAURI_WEBVIEW_AUTOMATION: "true" },
    // Not "inherit": a process of the webview that outlives the test would keep its output open,
    // and the runner would wait for it. A group of its own, to stop them all together.
    stdio: ["ignore", "pipe", "pipe"],
    detached: true,
  });
  driver.stdout.pipe(process.stdout);
  driver.stderr.pipe(process.stderr);
  let failure;
  driver.on("error", (error) => (failure = error));
  const url = `http://127.0.0.1:${port}`;
  await until("the driver", async () => {
    if (failure) return true;
    return call(`${url}/status`);
  });
  if (failure) throw failure;
  const stop = async () => {
    const ended = new Promise((done) => driver.once("exit", done));
    if (driver.exitCode === null && driver.signalCode === null) {
      process.kill(-driver.pid, "SIGKILL");
      await ended;
    }
    driver.stdout.destroy();
    driver.stderr.destroy();
  };
  return { url, stop };
}

export class App {
  constructor(session) {
    this.session = session;
  }

  static async open(driver, binary) {
    const { sessionId } = await call(`${driver.url}/session`, "POST", {
      capabilities: { alwaysMatch: { "webkitgtk:browserOptions": { binary, args: [] } } },
    });
    return new App(`${driver.url}/session/${sessionId}`);
  }

  close() {
    return call(this.session, "DELETE");
  }

  /** Runs the body of a function in the page, which may return a promise. */
  run(script, ...args) {
    return call(`${this.session}/execute/sync`, "POST", { script, args });
  }

  find(selector) {
    const using = { using: "css selector", value: selector };
    return until(selector, async () => {
      const found = await call(`${this.session}/element`, "POST", using);
      const at = `${this.session}/element/${found[ELEMENT]}`;
      return (await call(`${at}/displayed`)) && at;
    });
  }

  async click(selector) {
    await call(`${await this.find(selector)}/click`, "POST", {});
  }

  async type(selector, text) {
    await call(`${await this.find(selector)}/value`, "POST", { text });
  }

  /** Types where the focus is: the input of a terminal is not visible, so it cannot be found. */
  async typeInFocus(text) {
    const focused = await call(`${this.session}/element/active`);
    await call(`${this.session}/element/${focused[ELEMENT]}/value`, "POST", { text });
  }

  text(selector) {
    return this.run(
      "return [...document.querySelectorAll(arguments[0])].map((e) => e.textContent).join('\\n')",
      selector,
    );
  }

  /** Calls a command of the backend, and returns the error instead of throwing it. */
  invoke(command, args = {}) {
    return this.run(
      `return window.__TAURI_INTERNALS__.invoke(arguments[0], arguments[1]).then(
        (value) => ({ value }),
        (error) => ({ error: String(error?.message ?? error) }),
      )`,
      command,
      args,
    );
  }

  async screenshot() {
    return Buffer.from(await call(`${this.session}/screenshot`), "base64");
  }
}
