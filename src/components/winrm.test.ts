import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, expect, it } from "vitest";
import { store } from "../lib/stores.svelte";
import ConnectionModal from "./ConnectionModal.svelte";

const label = "Ignore TLS Certificate";

afterEach(() => {
  cleanup();
  store.connectionModalOpen = false;
  store.platform = "macos";
});

async function httpsOptions(platform: string): Promise<void> {
  store.platform = platform;
  store.openConnectionFormWithProtocol("winrm", 5985);
  render(ConnectionModal);
  await fireEvent.click(await screen.findByRole("button", { name: /Protocol \(WinRM\)/ }));
  expect(screen.queryByLabelText(label)).toBeNull();
  await fireEvent.click(screen.getByLabelText("Use HTTPS"));
}

it("can ignore the certificate of a WinRM server on Windows, and does not at first", async () => {
  await httpsOptions("windows");
  expect(screen.getByText(/Windows checks the certificate/)).toBeTruthy();
  const toggle = screen.getByRole("switch", { name: label });
  expect(toggle.getAttribute("aria-checked")).toBe("false");
  await fireEvent.click(toggle);
  expect(toggle.getAttribute("aria-checked")).toBe("true");
});

it("has no such option where the certificate is never checked", async () => {
  await httpsOptions("macos");
  expect(screen.getByText(/certificate of the server is not checked/)).toBeTruthy();
  expect(screen.queryByLabelText(label)).toBeNull();
});
