// @vitest-environment jsdom
import { useState } from "react";
import { vi, test, expect, afterEach } from "vitest";
import { render, screen, cleanup, fireEvent } from "@testing-library/react";
import SetLook from "./SetLook";
import type { AppSettings } from "./api";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

afterEach(() => cleanup());

const defaults: AppSettings = {
  notifyWaiting: true, notifyDone: true, notifyError: true,
  notifyConflict: true, notifyContext: true, notifyContextThreshold: 80,
  notifyStall: true, stallMinutes: 10,
  theme: "dark", language: "ko", density: "normal",
  terminalFont: "JetBrains Mono", terminalFontSize: 13, terminalLineHeight: 1.6,
  cursorShape: "block", lineHeightMigrated: true, webgl: true, hideInactive: true, scrollbackLines: 10000,
  preventSleep: true, minimizeToTray: true, restoreSessions: true, usageRefreshSecs: 30,
};

test("renders theme heading", () => {
  render(<SetLook settings={defaults} onChange={() => {}} />);
  expect(screen.getByRole("heading", { name: "화면" })).toBeTruthy();
});

test("dark theme radio is checked", () => {
  render(<SetLook settings={defaults} onChange={() => {}} />);
  const darkBtn = screen.getByRole("radio", { name: "다크" });
  expect(darkBtn.getAttribute("aria-checked")).toBe("true");
});

test("숫자 칸을 지나가기만 하면 변경으로 알리지 않고, 범위를 벗어난 값은 고쳐서 알린다", () => {
  const onChange = vi.fn();
  function Host() {
    const [s, set] = useState(defaults);
    return <SetLook settings={s} onChange={(p) => { onChange(p); set({ ...s, ...p }); }} />;
  }
  render(<Host />);
  const size = screen.getByLabelText("크기");
  fireEvent.blur(size);
  fireEvent.blur(screen.getByLabelText("줄 간격"));
  expect(onChange).not.toHaveBeenCalled();
  fireEvent.change(size, { target: { value: "99" } });
  fireEvent.blur(size);
  expect(onChange).toHaveBeenLastCalledWith({ terminalFontSize: 24 });
});

test("핑크 테마를 고를 수 있다", () => {
  const onChange = vi.fn();
  render(<SetLook settings={defaults} onChange={onChange} />);
  fireEvent.click(screen.getByRole("radio", { name: "핑크" }));
  expect(onChange).toHaveBeenCalledWith({ theme: "pink" });
});
