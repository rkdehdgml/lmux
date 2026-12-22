// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import { focusOf, SHORTCUTS } from "./keys";
import SetKeys from "./SetKeys";

afterEach(cleanup);

test("표의 모든 단축키를 보여 주고 동작 없는 단추는 없다", () => {
  render(<SetKeys />);
  for (const row of SHORTCUTS) expect(screen.getByText(row.label)).toBeTruthy();
  expect(screen.queryByText("변경")).toBeNull();
  expect(screen.queryByText("기본값으로")).toBeNull();
});

test("검색은 설명과 키로 거른다", () => {
  render(<SetKeys />);
  const search = screen.getByLabelText("단축키 검색");
  fireEvent.change(search, { target: { value: "분할" } });
  expect(screen.getByText("오른쪽으로 분할")).toBeTruthy();
  expect(screen.queryByText("새 세션")).toBeNull();
  fireEvent.change(search, { target: { value: "ctrl+k" } });
  expect(screen.getByText("세션 · 명령 찾기")).toBeTruthy();
  expect(screen.queryByText("/compact 보내기")).toBeNull(); // Ctrl+Shift+K는 "ctrl+k"가 아니다
  fireEvent.change(search, { target: { value: "없는것" } });
  expect(screen.getByText("맞는 단축키가 없어요")).toBeTruthy();
});

test("포커스 판정: xterm 안은 터미널, 일반 입력칸은 입력, 나머지는 그 밖", () => {
  document.body.innerHTML =
    '<div class="pane"><button id="b">x</button><div class="xterm"><textarea id="t"></textarea></div></div><input id="i">';
  expect(focusOf(document.getElementById("t"))).toBe("terminal");
  expect(focusOf(document.getElementById("i"))).toBe("input");
  expect(focusOf(document.getElementById("b"))).toBe("other"); // 패널 머리글 단추는 터미널이 아니다
  expect(focusOf(null)).toBe("other");
});
