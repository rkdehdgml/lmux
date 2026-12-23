// @vitest-environment jsdom
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import capability from "../src-tauri/capabilities/default.json";
import { installTitleDrag } from "./titleDrag";

const invoke = vi.hoisted(() => vi.fn(() => Promise.resolve()));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

let remove: () => void;
const byDefault = vi.fn(); // Tauri가 넣는 스크립트처럼 document에서 듣는다
const press = (id: string, init: MouseEventInit) => {
  const e = new MouseEvent("mousedown", { bubbles: true, cancelable: true, button: 0, detail: 1, ...init });
  document.getElementById(id)?.dispatchEvent(e);
  return e;
};

beforeEach(() => {
  vi.clearAllMocks();
  document.body.innerHTML = '<div id="bar" data-tauri-drag-region><button id="b">홈</button></div><p id="p">글</p>';
  document.addEventListener("mousedown", byDefault);
  remove = installTitleDrag();
});
afterEach(() => {
  remove();
  document.removeEventListener("mousedown", byDefault);
});

test("제목 줄을 누르면 window_drag로 시작하고 기본 처리는 막는다", () => {
  const e = press("bar", {});
  expect(invoke).toHaveBeenCalledExactlyOnceWith("window_drag");
  expect(byDefault).not.toHaveBeenCalled();
  expect(e.defaultPrevented).toBe(true);
});

test("두 번 누르기·오른쪽 단추·안쪽 단추·다른 곳은 기본 처리에 맡긴다", () => {
  press("bar", { detail: 2 });
  press("bar", { button: 2 });
  press("b", {});
  press("p", {});
  expect(invoke).not.toHaveBeenCalled();
  expect(byDefault).toHaveBeenCalledTimes(4);
});

test("window_drag 권한이 있다", () => {
  expect(capability.permissions).toContain("allow-window-drag");
});
