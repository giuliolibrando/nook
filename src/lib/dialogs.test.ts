/// <reference types="vite/client" />
import { afterEach, describe, expect, it } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { tick } from "svelte";
import DialogHost from "../components/DialogHost.svelte";
import { dialogs } from "./dialogs.svelte";

const sources = import.meta.glob<string>(["../**/*.ts", "../**/*.svelte", "!../**/*.test.ts"], {
  query: "?raw",
  import: "default",
  eager: true,
});

describe("in-app dialogs", () => {
  afterEach(() => {
    while (dialogs.current) dialogs.cancel();
    cleanup();
  });

  it("never uses the native JavaScript dialogs, which the macOS WebView does not show", () => {
    const native = /(?:\b(?:window|globalThis|self)\s*\.\s*|(?<![\w.$])(?<!async\s)(?<!function\s))(?:confirm|prompt|alert)\s*\(/;
    expect(Object.keys(sources).length).toBeGreaterThan(30);
    const offenders = Object.entries(sources)
      // The dialog store declares its own `confirm` method.
      .filter(([path]) => !path.endsWith("/dialogs.svelte.ts"))
      .filter(([, code]) => native.test(code))
      .map(([path]) => path);
    expect(offenders).toEqual([]);
    expect(native.test('if (!window.confirm("x")) return;')).toBe(true);
    expect(native.test('const v = prompt("x");')).toBe(true);
    expect(native.test('await dialogs.confirm({ title: "x" })')).toBe(false);
  });

  it("resolves confirm with the button the user presses", async () => {
    render(DialogHost);
    const declined = dialogs.confirm({ title: "Delete?", message: "Sure?", danger: true });
    await tick();
    expect(screen.getByRole("alertdialog").textContent).toContain("Delete?");
    await fireEvent.click(screen.getByText("Cancel"));
    expect(await declined).toBe(false);
    expect(screen.queryByRole("alertdialog")).toBeNull();

    const accepted = dialogs.confirm({ title: "Delete?", message: "Sure?", confirmLabel: "Delete" });
    await tick();
    await fireEvent.click(screen.getByText("Delete"));
    expect(await accepted).toBe(true);
  });

  it("returns typed values, keeps defaults, and resolves to null on Escape", async () => {
    render(DialogHost);
    const answer = dialogs.input({
      title: "Values",
      fields: [
        { name: "host", label: "host" },
        { name: "port", label: "port", initial: "443" },
      ],
    });
    await tick();
    await fireEvent.input(screen.getByLabelText("host"), { target: { value: "example" } });
    await fireEvent.click(screen.getByText("OK"));
    expect(await answer).toEqual({ host: "example", port: "443" });

    const cancelled = dialogs.input({ title: "Values", fields: [{ name: "a", label: "a" }] });
    await tick();
    await fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    expect(await cancelled).toBeNull();
  });

  it("queues simultaneous questions instead of dropping one", async () => {
    const first = dialogs.confirm({ title: "one", message: "" });
    const second = dialogs.confirm({ title: "two", message: "" });
    expect(dialogs.current?.options.title).toBe("one");
    dialogs.accept();
    expect(dialogs.current?.options.title).toBe("two");
    dialogs.cancel();
    expect(await first).toBe(true);
    expect(await second).toBe(false);
  });
});
