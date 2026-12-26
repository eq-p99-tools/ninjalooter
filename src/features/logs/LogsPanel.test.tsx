// @vitest-environment jsdom
import { act, fireEvent, render, screen, waitFor, cleanup } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { AppProviders } from "../../app/AppProviders";
import { THEME_OPTIONS } from "../../app/theme";
import { mockIPC, mockWindows, clearMocks } from "@tauri-apps/api/mocks";
import { LogsPanel } from "./LogsPanel";

afterEach(() => {
  cleanup();
  clearMocks();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

it("uses the system palette and supports every named proxy theme", () => {
  vi.stubGlobal("matchMedia", () => ({
    matches: false, addEventListener: vi.fn(), removeEventListener: vi.fn(),
  }));
  const view = render(<AppProviders><div /></AppProviders>);
  expect(document.documentElement.dataset.theme).toBe("light");
  for (const { value } of THEME_OPTIONS) {
    if (value === "system") continue;
    view.rerender(<AppProviders theme={value}><div /></AppProviders>);
    expect(document.documentElement.dataset.theme).toBe(value);
  }
});

it("reads and clears logs through the desktop command contract", async () => {
  const calls: string[] = [];
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  mockWindows("main");
  mockIPC((cmd, args) => {
    if (cmd === "plugin:window|set_theme") return;
    calls.push(cmd);
    if (cmd === "get_recent_logs") {
      expect(args).toMatchObject({ limit: 5000, minLevel: "INFO" });
      return { lines: [], file_path: "ninjalooter.log" };
    }
  });
  render(<AppProviders><LogsPanel /></AppProviders>);
  await screen.findByText("Log file: ninjalooter.log");
  fireEvent.click(screen.getByRole("button", { name: "Clear" }));
  await waitFor(() => expect(calls).toEqual(["get_recent_logs", "clear_logs", "get_recent_logs"]));
});

it("reveals buffered debug lines, changes wrapping and clears history", async () => {
  let lines = ["DEBUG", "INFO"].map((level) => ({
    timestamp: "12:00:00", level, target: "raid", message: level + " message",
  }));
  const client = {
    getRecentLogs: vi.fn(async (_limit?: number, level?: string) => ({
      lines: lines.filter((line) => level === "DEBUG" || line.level === level),
      file_path: "ninjalooter.log",
    })),
    clearLogs: vi.fn(async () => { lines = []; }),
  };
  render(<AppProviders client={client}><LogsPanel /></AppProviders>);
  await screen.findByText("INFO message");
  expect(screen.queryByText("DEBUG message")).toBeNull();
  expect(client.getRecentLogs).toHaveBeenCalledWith(5000, "INFO");
  expect(screen.getByLabelText("Auto-scroll").matches(":checked")).toBe(true);
  expect(screen.getByRole("list").classList.contains("nowrap")).toBe(true);
  fireEvent.click(screen.getByLabelText("Word wrap"));
  expect(screen.getByRole("list").classList.contains("nowrap")).toBe(false);
  fireEvent.change(screen.getByRole("combobox"), { target: { value: "DEBUG" } });
  await screen.findByText("DEBUG message");
  fireEvent.click(screen.getByRole("button", { name: "Clear" }));
  await waitFor(() => expect(screen.getByRole("log").textContent).toBe("No log lines yet."));
  expect(client.clearLogs).toHaveBeenCalledOnce();
});

it("follows new lines in a full log and stays put without any", async () => {
  vi.useFakeTimers();
  let first = 1;
  const client = {
    // Full at two lines: a new line pushes out the oldest.
    getRecentLogs: vi.fn(async () => ({
      lines: [first, first + 1].map((n) => ({
        timestamp: "12:00:0" + n, level: "INFO", target: "raid", message: "line " + n,
      })),
      file_path: null,
    })),
    clearLogs: vi.fn(async () => {}),
  };
  const poll = () => act(() => vi.advanceTimersByTimeAsync(1500));
  render(<AppProviders client={client}><LogsPanel /></AppProviders>);
  await poll();
  const log = screen.getByRole("log");
  Object.defineProperty(log, "scrollHeight", { value: 500 });

  first = 2;
  await poll();
  expect(screen.getByText("line 3")).toBeTruthy();
  expect(log.scrollTop).toBe(500);

  log.scrollTop = 100;
  await poll();
  expect(log.scrollTop).toBe(100);
});
