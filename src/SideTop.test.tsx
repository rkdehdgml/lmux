// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { ChatMenu, SideHead, SpaceTabs, WorkMenu } from "./SideTop";
import { TopActions } from "./TopActions";

afterEach(cleanup);

const menu = (over: Partial<Parameters<typeof WorkMenu>[0]> = {}) => {
  const on = { onNewSession: vi.fn(), onFind: vi.fn(), onScreen: vi.fn() };
  render(<WorkMenu screen="term" menus {...on} {...over} />);
  return on;
};

test("작업 메뉴: 새 세션·찾기·홈·워크플로·옵시디언 순서이고 누르면 저마다 제 일을 한다", () => {
  const on = menu();
  const rows = screen.getAllByRole("button");
  expect(rows.map((b) => b.querySelector(".side-row-text")!.textContent)).toEqual(["새 세션", "찾기", "홈", "워크플로", "옵시디언"]);
  rows.forEach((b) => fireEvent.click(b));
  expect(on.onScreen.mock.calls).toEqual([["home"], ["wf"], ["ob"]]);
  expect(on.onNewSession).toHaveBeenCalledTimes(1);
  expect(on.onFind).toHaveBeenCalledTimes(1);
});

test("작업 메뉴: 지금 보는 화면만 켜지고, 터미널이면 아무것도 켜지지 않는다", () => {
  menu({ screen: "wf" });
  expect(screen.getAllByRole("button", { pressed: true }).map((b) => b.textContent)).toEqual(["워크플로"]);
  cleanup();
  menu();
  expect(screen.queryByRole("button", { pressed: true })).toBeNull();
});

test("작업 메뉴: 워크플로를 끄면 워크플로와 옵시디언이 없다", () => {
  menu({ menus: false });
  expect(screen.queryByText("워크플로")).toBeNull();
  expect(screen.queryByText("옵시디언")).toBeNull();
  expect(screen.getByText("홈")).toBeTruthy();
});

test("작업·채팅: 고른 쪽만 켜지고, 읽지 않은 수가 이름에 들어가며, 방향키로 옮긴다", () => {
  const onSpace = vi.fn();
  render(<SpaceTabs space="work" unread={2} onSpace={onSpace} />);
  expect(screen.getByRole("tab", { selected: true }).textContent).toBe("작업");
  const chat = screen.getByRole("tab", { name: "채팅 · 읽지 않은 메시지 2" });
  expect(chat.tabIndex).toBe(-1);
  fireEvent.click(chat);
  fireEvent.keyDown(screen.getByRole("tab", { name: "작업" }), { key: "ArrowRight" });
  expect(onSpace.mock.calls).toEqual([["chat"], ["chat", true]]);
  expect(document.activeElement).toBe(chat);
  cleanup();
  render(<SpaceTabs space="chat" unread={0} onSpace={onSpace} />);
  expect(document.querySelector(".count-badge")).toBeNull();
});

test("채팅 메뉴: 봇이 없으면 대화방을 만들 수 없고 이유를 알려 준다", () => {
  const on = { onNewRoom: vi.fn(), onNewBot: vi.fn(), onFind: vi.fn() };
  render(<ChatMenu noBots {...on} />);
  const room = screen.getByRole<HTMLButtonElement>("button", { name: "새 대화방" });
  expect(room.disabled).toBe(true);
  expect(room.title).toContain("먼저 봇");
  fireEvent.click(screen.getByRole("button", { name: "새 봇" }));
  expect(on.onNewBot).toHaveBeenCalledTimes(1);
});

test("로고는 홈으로, 접기 단추는 지금 상태를 알려 준다", () => {
  const onHome = vi.fn();
  const onToggle = vi.fn();
  render(<SideHead open onHome={onHome} onToggle={onToggle} />);
  fireEvent.click(screen.getByRole("button", { name: "Lmux 홈" }));
  fireEvent.click(screen.getByRole("button", { name: "사이드바 접기 · 펴기", pressed: true }));
  expect([onHome.mock.calls.length, onToggle.mock.calls.length]).toEqual([1, 1]);
});

const actions = (over: Partial<Parameters<typeof TopActions>[0]> = {}) => {
  const on = { onNeed: vi.fn(), onChanges: vi.fn() };
  render(<TopActions need={0} changesOf="쇼핑몰" open={false} {...on} {...over} />);
  return on;
};

test("확인할 것이 있을 때만 수를 붙이고, 99를 넘으면 줄여 쓴다", () => {
  actions({ need: 3 });
  expect(screen.getByRole("button", { name: "확인 필요 3" }).querySelector(".count-badge")!.textContent).toBe("3");
  cleanup();
  actions({ need: 120 });
  expect(screen.getByRole("button", { name: "확인 필요 120" }).querySelector(".count-badge")!.textContent).toBe("99+");
  cleanup();
  const on = actions();
  expect(document.querySelector(".count-badge")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "확인 필요 0" }));
  expect(on.onNeed).toHaveBeenCalledTimes(1);
});

test("변경은 어느 프로젝트인지 알려 주고, 프로젝트가 없으면 누를 수 없다", () => {
  const first = actions();
  const open = screen.getByRole("button", { name: "변경 사항 · 쇼핑몰" });
  expect(open.title).toContain("쇼핑몰");
  fireEvent.click(open);
  expect(first.onChanges).toHaveBeenCalledTimes(1);
  cleanup();
  actions({ open: true });
  expect(screen.getByRole("button", { name: "변경 사항 · 쇼핑몰", pressed: true }).title).toContain("돌아가기");
  cleanup();
  const on = actions({ changesOf: undefined });
  const button = screen.getByRole<HTMLButtonElement>("button", { name: "변경 사항" });
  expect(button.disabled).toBe(true);
  fireEvent.click(button);
  expect(on.onChanges).not.toHaveBeenCalled();
});
