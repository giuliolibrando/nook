import { afterEach, expect, it } from "vitest";
import { focusFirstField, modalFocus } from "./modalFocus";

const nextFrame = () => new Promise((resolve) => requestAnimationFrame(resolve));
const field = (id: string) => document.getElementById(id) as HTMLElement;

afterEach(() => document.body.replaceChildren());

it("puts the cursor in the first field, unless the user went to another one meanwhile", async () => {
  document.body.innerHTML = `<input id="behind" /><button id="tab"></button>
    <input id="name" /><input id="host" />`;
  for (const [meanwhile, after] of [["behind", "name"], ["tab", "name"], ["host", "host"]]) {
    field("behind").focus();
    focusFirstField(() => field("name"));
    field(meanwhile).focus();
    await nextFrame();
    expect(document.activeElement?.id, meanwhile).toBe(after);
  }
});

it("names a dialog for screen readers, unless it has a role", () => {
  document.body.innerHTML = `<div id="plain"><h3>Export</h3></div>
    <div id="own"><div role="alertdialog"><h3>Delete?</h3></div></div>`;
  const close = [modalFocus(field("plain")), modalFocus(field("own"))];
  expect(field("plain").getAttribute("role")).toBe("dialog");
  expect(field(field("plain").getAttribute("aria-labelledby") ?? "").textContent).toBe("Export");
  expect(field("own").hasAttribute("role")).toBe(false);
  close.forEach((end) => end());
});
