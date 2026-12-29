import { afterEach, expect, it } from "vitest";
import { focusFirstField } from "./modalFocus";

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
