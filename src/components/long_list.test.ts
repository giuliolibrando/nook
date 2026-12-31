import { cleanup, fireEvent, render } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { store } from "../lib/stores.svelte";
import Sidebar from "./Sidebar.svelte";

/** Tells the observer that a place came near, as scrolling does. */
let near: Map<Element, () => void>;

beforeEach(() => {
  near = new Map();
  vi.stubGlobal(
    "IntersectionObserver",
    class {
      constructor(private readonly tell: (entries: { isIntersecting: boolean }[]) => void) {}
      observe(place: Element): void {
        near.set(place, () => this.tell([{ isIntersecting: true }]));
      }
      disconnect(): void {}
    },
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  store.connections = [];
  store.groups = [];
  store.expandedGroups = {};
});

function show(hosts: number): HTMLElement {
  store.connections = Array.from({ length: hosts }, (_, i) => ({
    id: `c-${i}`,
    name: `host ${i}`,
    host: "192.0.2.9",
    port: 22,
    protocol: "ssh",
    tags: [],
    group_id: i < hosts / 2 ? "g" : null,
    sort_order: i,
  })) as never;
  store.groups = [{ id: "g", name: "Group", parent_id: null, sort_order: 0 }] as never;
  store.expandedGroups = { g: true };
  store.loading = false;
  store.sidebarOpen = true;
  store.activeRail = "connections";
  return render(Sidebar).container;
}

const rows = (root: HTMLElement): number => root.querySelectorAll("[data-conn]").length;

it("makes every row of a short list at once", () => {
  expect(rows(show(100))).toBe(100);
});

it("makes the rows of a long list as they come near", async () => {
  const root = show(1000);
  expect(rows(root)).toBe(0);
  const places = [...root.querySelectorAll<HTMLElement>("[data-rows-later]")];
  // The scroll bar is as long as with all of them.
  expect(places.reduce((sum, p) => sum + parseInt(p.style.height), 0)).toBe(1000 * 29);
  near.get(places[0])?.();
  await tick();
  expect(rows(root)).toBe(40);
});

it("reaches with the keys the rows that are not there yet", async () => {
  const root = show(1000);
  const group = root.querySelector<HTMLElement>("[data-group]");
  group?.focus();
  await fireEvent.keyDown(group as HTMLElement, { key: "ArrowDown" });
  expect((document.activeElement as HTMLElement).dataset.conn).toBe("c-0");
  await fireEvent.keyDown(document.activeElement as HTMLElement, { key: "End" });
  expect((document.activeElement as HTMLElement).dataset.conn).toBe("c-999");
  expect(store.selectedConnectionId).toBe("c-999");
});

it("selects every server listed, also those not there yet", async () => {
  const root = show(1000);
  const group = root.querySelector<HTMLElement>("[data-group]") as HTMLElement;
  await fireEvent.keyDown(group, { key: "ArrowDown" });
  await fireEvent.keyDown(document.activeElement as HTMLElement, { key: "a", ctrlKey: true });
  expect(store.selectedConnectionIds).toHaveLength(1000);
  expect(store.selectedConnectionId).toBe("c-0");
  const field = root.querySelector<HTMLInputElement>("input[type=text]") as HTMLInputElement;
  await fireEvent.input(field, { target: { value: "host 99" } });
  await fireEvent.keyDown(field, { key: "ArrowDown" });
  await fireEvent.keyDown(document.activeElement as HTMLElement, { key: "a", metaKey: true });
  expect(store.selectedConnectionIds).toHaveLength(11);
  await fireEvent.keyDown(field, { key: "a", ctrlKey: true });
  expect(store.selectedConnectionIds).toHaveLength(11);
});

it("goes from the search field to what was found", async () => {
  const open = vi.spyOn(store, "openConnection").mockResolvedValue(undefined as never);
  const root = show(100);
  const field = root.querySelector<HTMLInputElement>("input[type=text]") as HTMLInputElement;
  await fireEvent.input(field, { target: { value: "host 1" } });
  await fireEvent.keyDown(field, { key: "Enter" });
  expect((document.activeElement as HTMLElement).dataset.conn).toBe("c-1");
  expect(open).not.toHaveBeenCalled();
  await fireEvent.input(field, { target: { value: "host 77" } });
  await fireEvent.keyDown(field, { key: "Enter" });
  expect(open).toHaveBeenCalledWith(expect.objectContaining({ id: "c-77" }));
  open.mockRestore();
  store.searchQuery = "";
});
