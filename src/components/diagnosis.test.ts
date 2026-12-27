import { fireEvent, render, screen } from "@testing-library/svelte";
import { expect, it, vi } from "vitest";
import type { ConnectionDto, DiagnosisFinding } from "../lib/types";

const diagnose = vi.hoisted(() => vi.fn());
vi.mock("../lib/api", async (original) => ({
  ...(await original<typeof import("../lib/api")>()),
  diagnoseConnection: diagnose,
}));

import { store } from "../lib/stores.svelte";
import DiagnosisModal from "./DiagnosisModal.svelte";

it("shows what was found with its advice, and starts again when asked", async () => {
  const finding = (f: Partial<DiagnosisFinding>): DiagnosisFinding => ({ status: "ok", code: "", subject: "", value: "", output: "", ...f });
  diagnose.mockImplementation(async (_id: string, tell: (f: DiagnosisFinding) => void) => {
    tell(finding({ code: "name_resolved", subject: "web.lan", value: "192.0.2.7" }));
    tell(finding({ status: "failed", code: "port_refused", subject: "web.lan:22" }));
  });
  store.diagnosing = { id: "c-1", name: "web" } as ConnectionDto;
  render(DiagnosisModal);
  expect(await screen.findByText("web.lan is 192.0.2.7")).toBeTruthy();
  expect(screen.getByText("web.lan:22 refuses the connection")).toBeTruthy();
  expect(screen.getByText(/nothing listens on that port/)).toBeTruthy();
  expect(screen.queryByText("Nothing wrong was found")).toBeNull();

  diagnose.mockImplementation(async (_id: string, tell: (f: DiagnosisFinding) => void) => tell(finding({ code: "login_worked" })));
  await fireEvent.click(await screen.findByRole("button", { name: "Check Again" }));
  expect(await screen.findByText("Nothing wrong was found")).toBeTruthy();
  expect(screen.getAllByRole("listitem")).toHaveLength(2);
  await fireEvent.click(screen.getByRole("button", { name: "Close" }));
  expect(store.diagnosing).toBeNull();
});
