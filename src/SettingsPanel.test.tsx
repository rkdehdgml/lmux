// @vitest-environment jsdom
import { vi, test, expect, beforeEach, afterEach } from "vitest";
import { render, screen, cleanup, fireEvent, waitFor } from "@testing-library/react";
import SettingsPanel from "./SettingsPanel";
import { DEFAULT_SETTINGS } from "./api";

const mockSettings = { ...DEFAULT_SETTINGS };

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn().mockImplementation((cmd: string) => {
    if (cmd === "get_settings") return Promise.resolve(mockSettings);
    if (cmd === "save_settings") return Promise.resolve();
    return Promise.resolve();
  }),
}));

beforeEach(() => {
  vi.clearAllMocks();
  Object.defineProperty(window, "matchMedia", {
    writable: true,
    value: vi.fn().mockReturnValue({
      matches: false,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }),
  });
});

afterEach(() => {
  cleanup();
});

test("renders settings nav items", async () => {
  render(<SettingsPanel onClose={() => {}} />);
  expect(screen.getByRole("button", { name: "셸 프로필" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "알림" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "정보 · 업데이트" })).toBeTruthy();
});

test("renders initial screen heading", async () => {
  render(<SettingsPanel onClose={() => {}} />);
  expect(screen.getByRole("heading", { name: "셸 프로필" })).toBeTruthy();
});

test("mobile nav item is present", async () => {
  render(<SettingsPanel onClose={() => {}} />);
  expect(await screen.findByRole("button", { name: /모바일/i })).toBeTruthy();
});

test("renders mobile tab content when initialTab is mobile", async () => {
  render(<SettingsPanel onClose={() => {}} initialTab="mobile" />);
  expect(await screen.findByRole("heading", { level: 2, name: /모바일/ })).toBeTruthy();
});

test("save button shows saved-ok feedback after successful save", async () => {
  render(<SettingsPanel onClose={() => {}} />);

  const saveBtn = screen.getByRole("button", { name: "저장" });
  fireEvent.click(saveBtn);

  await waitFor(() => {
    expect(screen.getByRole("button", { name: "저장됨 ✓" })).toBeTruthy();
  });
  await waitFor(() => {
    expect(screen.getByRole("button", { name: "저장됨 ✓" }).className).toContain("saved-ok");
  });
});

test("저장에 실패하면 이유를 알린다", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  vi.mocked(invoke).mockImplementation((cmd: string) =>
    cmd === "save_settings"
      ? Promise.reject("저장하지 못했어요: 디스크 오류")
      : Promise.resolve(mockSettings),
  );
  render(<SettingsPanel onClose={() => {}} />);
  fireEvent.click(screen.getByRole("button", { name: "저장" }));
  await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("디스크 오류"));
});
