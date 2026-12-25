// Uses the app as built, in its own window: node --test e2e/app.test.mjs
// NOOK_BINARY is the program to try. It gets a home of its own, so it sees nothing of the user.
// Linux only, where the webview can be driven; it needs a display (xvfb-run) and WebKitWebDriver.

import assert from "node:assert/strict";
import { existsSync, mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { after, afterEach, before, test } from "node:test";

import { App, ENTER, startDriver, until } from "./webdriver.mjs";

const binary = resolve(process.env.NOOK_BINARY ?? "target/debug/nook");
const home = mkdtempSync(join(tmpdir(), "nook-e2e-"));
const connections = join(home, "config", "nook", "connections.toml");

let driver;
let app;

before(async () => {
  const folders = { XDG_CONFIG_HOME: "config", XDG_DATA_HOME: "data", XDG_CACHE_HOME: "cache" };
  const env = { HOME: home, SHELL: "/bin/sh", LANG: "C.UTF-8" };
  for (const [name, folder] of Object.entries(folders)) {
    env[name] = join(home, folder);
    mkdirSync(env[name]);
  }
  driver = await startDriver(4455, env);
  app = await App.open(driver, binary);
});

afterEach(async (context) => {
  if (context.passed !== false || !app || !process.env.NOOK_SCREENSHOTS) return;
  mkdirSync(process.env.NOOK_SCREENSHOTS, { recursive: true });
  const file = join(process.env.NOOK_SCREENSHOTS, `${context.name.replaceAll(" ", "-")}.png`);
  await app.screenshot().then((image) => writeFileSync(file, image), console.error);
});

after(async () => {
  await app?.close().catch(() => {});
  await driver?.stop();
  try {
    rmSync(home, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  } catch (error) {
    // The webview may still write in its cache, which says nothing about the app.
    console.warn(`${home} was not removed: ${error.message}`);
  }
});

test("the window opens and reads its configuration", async () => {
  await app.find(".sidebar-footer");
  await until("no connections", async () => (await app.text(".sidebar-footer")).includes("0 host"));
  const settings = await app.invoke("get_settings");
  assert.equal(settings.error, undefined);
  assert.ok(settings.value.config_dir.startsWith(home), settings.value.config_dir);
});

test("the window cannot call what is only for the bar of the server browser", async () => {
  const refused = await app.invoke("server_browser_state_cmd");
  assert.match(refused.error ?? "", /not allowed/);
});

test("a new connection is saved", async () => {
  await app.click("[aria-label='New Connection']");
  await app.type("[placeholder^='Filter protocols']", `ssh${ENTER}`);
  await app.type("[aria-label='Connection name']", "e2e server");
  await app.type("[aria-label='Host']", "192.0.2.1");
  await app.click(".save-btn");
  await until("the connection in the sidebar", async () =>
    (await app.text(".sidebar-footer")).includes("1 host"),
  );
  assert.match(readFileSync(connections, "utf8"), /host = "192\.0\.2\.1"/);
});

test("a local shell runs what is typed", async () => {
  await app.click("[aria-label='New Local Shell']");
  const marker = join(home, "typed");
  await until("the prompt", async () => (await app.text(".xterm-rows")).trim());
  await until("the focus in the terminal", () =>
    app.run("return document.activeElement?.className === 'xterm-helper-textarea'"),
  );
  await app.typeInFocus(`echo $((6 * 7)) | tee ${marker}${ENTER}`);
  await until("the file that the command writes", () => existsSync(marker));
  await until("its output", async () => /^42\s*$/m.test(await app.text(".xterm-rows > div")));
});

test("the connection is there after a restart", async () => {
  await app.close();
  app = await App.open(driver, binary);
  await until("the connection in the sidebar", async () =>
    (await app.text(".sidebar-footer")).includes("1 host"),
  );
  assert.match(await app.text("body"), /e2e server/);
});
