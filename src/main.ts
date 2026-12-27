import { mount } from "svelte";
import "@fortawesome/fontawesome-free/css/all.min.css";
import "@xterm/xterm/css/xterm.css";
import "./app.css";
import Root from "./Root.svelte";
import ServerBrowserBar from "./components/ServerBrowserBar.svelte";
import { isServerBrowserBar } from "./lib/serverBrowser";

const target = document.getElementById("app");
if (!target) {
  throw new Error("Missing #app mount point");
}

mount(isServerBrowserBar() ? ServerBrowserBar : Root, { target });
