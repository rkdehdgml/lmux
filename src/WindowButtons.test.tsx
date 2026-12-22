// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import tauriConf from "../src-tauri/tauri.conf.json";
import capability from "../src-tauri/capabilities/default.json";
import { WindowButtons } from "./WindowButtons";

const win = vi.hoisted(() => ({
  minimize: vi.fn(() => Promise.resolve()),
  toggleMaximize: vi.fn(() => Promise.resolve()),
  close: vi.fn(() => Promise.resolve()),
  isMaximized: vi.fn(() => Promise.resolve(false)),
  onResized: vi.fn((_: () => void) => Promise.resolve(() => {})),
}));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => win }));

beforeEach(() => {
  vi.clearAllMocks();
  win.isMaximized.mockResolvedValue(false);
});
afterEach(cleanup);

test("창 단추 세 개가 최소화·최대화·닫기를 부른다", async () => {
  await act(async () => void render(<WindowButtons />));
  fireEvent.click(screen.getByRole("button", { name: "최소화" }));
  fireEvent.click(screen.getByRole("button", { name: "최대화" }));
  fireEvent.click(screen.getByRole("button", { name: "닫기" }));
  expect(win.minimize).toHaveBeenCalledTimes(1);
  expect(win.toggleMaximize).toHaveBeenCalledTimes(1);
  expect(win.close).toHaveBeenCalledTimes(1); // destroy가 아니어야 트레이로 숨기는 처리를 탄다
});

test("최대화하면 단추가 '이전 크기로'로 바뀐다", async () => {
  await act(async () => void render(<WindowButtons />));
  win.isMaximized.mockResolvedValue(true);
  await act(async () => win.onResized.mock.calls[0][0]());
  expect(screen.getByRole("button", { name: "이전 크기로" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "최대화" })).toBeNull();
});

test("창 크기 구독은 화면을 떠날 때 풀고, 구독에 실패해도 단추는 남는다", async () => {
  const off = vi.fn();
  win.onResized.mockResolvedValueOnce(off);
  let view!: ReturnType<typeof render>;
  await act(async () => void (view = render(<WindowButtons />)));
  await act(async () => view.unmount());
  expect(off).toHaveBeenCalledTimes(1);

  win.onResized.mockRejectedValueOnce(new Error("거절"));
  await act(async () => void (view = render(<WindowButtons />)));
  expect(screen.getByRole("button", { name: "닫기" })).toBeTruthy();
  await act(async () => view.unmount()); // 처리되지 않은 거부가 있으면 vitest가 실패로 처리한다
});

test("창 조작이 거절되면 안내를 넘긴다", async () => {
  const onError = vi.fn();
  win.minimize.mockRejectedValueOnce(new Error("권한 없음"));
  await act(async () => void render(<WindowButtons onError={onError} />));
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "최소화" })));
  expect(onError).toHaveBeenCalledWith(expect.stringContaining("권한 없음"));
});

test("눌러도 터미널의 초점을 빼앗지 않는다", async () => {
  await act(async () => void render(<WindowButtons />));
  // fireEvent는 기본 동작이 막히면 false를 돌려준다.
  expect(fireEvent.mouseDown(screen.getByRole("button", { name: "최소화" }))).toBe(false);
});

test("기본 제목 표시줄을 끄고 창 단추에 필요한 권한을 연다", () => {
  expect(tauriConf.app.windows[0].decorations).toBe(false);
  for (const name of ["start-dragging", "minimize", "toggle-maximize", "close"])
    expect(capability.permissions).toContain(`core:window:allow-${name}`);
});
