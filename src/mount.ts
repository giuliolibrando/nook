import { mount } from "svelte";
import Root from "./Root.svelte";
import ServerBrowserBar from "./components/ServerBrowserBar.svelte";
import { isServerBrowserBar } from "./lib/serverBrowser";

const target = document.getElementById("app");
if (!target) {
  throw new Error("Missing #app mount point");
}

mount(isServerBrowserBar() ? ServerBrowserBar : Root, { target });
