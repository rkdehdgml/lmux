// @vitest-environment jsdom
import { act, cleanup, render, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { DEFAULT_SETTINGS } from "./api";
import { fontStack } from "./fonts";
import { setTerminalPrefs } from "./terminalPrefs";

// xterm은 canvas가 필요해 jsdom에서 돌지 않는다. 설정이 터미널 옵션에 닿는 길만 본다.
const made: { options: Record<string, unknown> }[] = [];
const fits = vi.fn();
const order: string[] = [];
vi.mock("@xterm/xterm", () => ({
  Terminal: class {
    options: Record<string, unknown>;
    cols = 80;
    rows = 24;
    constructor(options: Record<string, unknown>) {
      this.options = { ...options };
      made.push(this);
    }
    loadAddon() {}
    attachCustomKeyEventHandler() {}
    open() { order.push("open"); }
    clearTextureAtlas() { order.push("atlas"); }
    onData() {}
    onBinary() {}
    onResize() { order.push("onResize"); }
    hasSelection() { return false; }
    dispose() {}
  },
}));
vi.mock("@xterm/addon-fit", () => ({ FitAddon: class { fit = fits; } }));
vi.mock("@xterm/addon-webgl", () => ({ WebglAddon: class { constructor() { order.push("webgl"); } onContextLoss() {} dispose() {} } }));
vi.mock("@xterm/xterm/css/xterm.css", () => ({}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string) => {
    order.push(cmd);
    return cmd === "session_attach" ? { run: 1, exit_code: null } : undefined;
  }),
  Channel: class { onmessage: unknown },
}));

import { TerminalView } from "./TerminalView";

beforeEach(() => {
  made.length = 0;
  order.length = 0;
  fits.mockClear();
  Object.defineProperty(document, "fonts", { configurable: true, value: { load: vi.fn(async () => []) } });
  setTerminalPrefs({ ...DEFAULT_SETTINGS, terminalFont: "Fira Code", terminalFontSize: 15, terminalLineHeight: 1.3, cursorShape: "bar" });
});
afterEach(() => cleanup());

const show = () => render(<TerminalView sessionId="s1" run={1} osBuild={26000} focused={false} />);

test("터미널은 설정 화면에서 고른 글꼴·크기·줄 간격·커서로 만들어진다", async () => {
  show();
  await waitFor(() => expect(made).toHaveLength(1));
  expect(made[0].options).toMatchObject({
    fontFamily: fontStack("Fira Code"),
    fontSize: 15,
    lineHeight: 1.3,
    cursorStyle: "bar",
  });
});

test("설정을 저장하면 열려 있는 터미널이 새 글꼴로 바뀌고 칸 수를 다시 잰다", async () => {
  show();
  await waitFor(() => expect(made).toHaveLength(1));
  await waitFor(() => expect(fits).toHaveBeenCalled()); // 접속이 끝나 구독도 끝난 뒤
  fits.mockClear();
  await act(async () => {
    setTerminalPrefs({ ...DEFAULT_SETTINGS, terminalFont: "Space Mono", terminalFontSize: 18, cursorShape: "underline" });
  });
  await waitFor(() => expect(made[0].options.fontFamily).toBe(fontStack("Space Mono")));
  expect(made[0].options).toMatchObject({ fontSize: 18, cursorStyle: "underline" });
  expect(fits).toHaveBeenCalled();
  // 바뀌기 전에 글꼴 파일을 먼저 불러온다(안 그러면 글자 크기를 잘못 잰다).
  expect(document.fonts.load).toHaveBeenCalledWith(expect.stringContaining("Space Mono"));
});

test("크기 알림은 처음 크기를 보내기 전에 연결한다(그 사이 글꼴이 바뀌어도 놓치지 않는다)", async () => {
  show();
  await waitFor(() => expect(order).toContain("session_attach"));
  expect(order.indexOf("onResize")).toBeGreaterThanOrEqual(0);
  expect(order.indexOf("onResize")).toBeLessThan(order.indexOf("session_resize"));
});

test("글꼴 파일이 늦게 오는 순서가 뒤바뀌어도 마지막으로 저장한 설정이 남는다", async () => {
  const pending: { family: string; done: () => void }[] = [];
  (document.fonts.load as ReturnType<typeof vi.fn>).mockImplementation(
    (spec: string) => new Promise((resolve) => pending.push({ family: spec, done: () => resolve([]) })),
  );
  show();
  // 처음 글꼴을 부르는 중에 설정이 두 번 바뀌어도(첫 로딩이 끝나기 전) 놓치지 않는다.
  await waitFor(() => expect(pending.length).toBe(1));
  await act(async () => {
    setTerminalPrefs({ ...DEFAULT_SETTINGS, terminalFont: "Space Mono" });
    setTerminalPrefs({ ...DEFAULT_SETTINGS, terminalFont: "Hack", terminalFontSize: 20 });
  });
  await waitFor(() => expect(pending.length).toBe(3));
  // 나중에 고른 것이 먼저 도착하고, 먼저 고른 것이 늦게 도착한다.
  await act(async () => {
    pending[2].done();
    pending[1].done();
    pending[0].done();
  });
  await waitFor(() => expect(made).toHaveLength(1));
  await waitFor(() => expect(made[0].options.fontSize).toBe(20));
  expect(made[0].options.fontFamily).toBe(fontStack("Hack"));
});

test("터미널을 닫은 뒤의 설정 변경은 아무것도 건드리지 않는다", async () => {
  const view = show();
  await waitFor(() => expect(made).toHaveLength(1));
  await waitFor(() => expect(fits).toHaveBeenCalled());
  view.unmount();
  fits.mockClear();
  await act(async () => {
    setTerminalPrefs({ ...DEFAULT_SETTINGS, terminalFont: "Hack" });
  });
  expect(fits).not.toHaveBeenCalled();
});

test("스크롤백은 설정값을 따르고, GPU 가속을 끄면 WebGL을 붙이지 않는다", async () => {
  setTerminalPrefs({ ...DEFAULT_SETTINGS, scrollbackLines: 5000, webgl: false });
  show();
  await waitFor(() => expect(order).toContain("session_attach"));
  expect(made[0].options.scrollback).toBe(5000);
  expect(order).not.toContain("webgl");
  await act(async () => {
    setTerminalPrefs({ ...DEFAULT_SETTINGS, scrollbackLines: 50000, webgl: false });
  });
  await waitFor(() => expect(made[0].options.scrollback).toBe(50000));
});

test("글꼴 응답이 오지 않아도 터미널을 열고, 늦게 오면 다시 잰다", async () => {
  let arrive = () => {};
  (document.fonts.load as ReturnType<typeof vi.fn>).mockImplementation(() => new Promise((r) => (arrive = () => r([]))));
  show();
  await waitFor(() => expect(order).toContain("session_attach"), { timeout: 3000 });
  expect(order).toContain("open");
  expect(order).not.toContain("atlas");
  fits.mockClear();
  await act(async () => arrive());
  await waitFor(() => expect(order).toContain("atlas"));
  await waitFor(() => expect(fits).toHaveBeenCalled());
  expect(made[0].options.fontFamily).toBe(fontStack("Fira Code"));
  // 설정을 바꿀 때 글꼴이 오지 않아도 크기는 반영된다.
  await act(async () => setTerminalPrefs({ ...DEFAULT_SETTINGS, terminalFont: "Hack", terminalFontSize: 20 }));
  await waitFor(() => expect(made[0].options.fontSize).toBe(20), { timeout: 3000 });
});
