// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import type { AccountSummary, Project, SessionRecord, WfNode, WorkflowRun } from "./api";
import type { ChatAsk } from "./chat/useChat";
import { NeedList } from "./NeedList";
import { SessionPanel } from "./SessionPanel";
import { fitHeld, releaseFit } from "./fitGate";
import { loadSideWidth, SidebarGrip } from "./SidebarGrip";
import { StatusBar } from "./StatusBar";
import { UsageBar } from "./UsageBar";
import { workflowTurns } from "./workflow";

vi.mock("./TerminalView", () => ({ TerminalView: () => null }));
beforeAll(() => {
  HTMLDialogElement.prototype.showModal = function () { this.setAttribute("open", ""); };
  HTMLDialogElement.prototype.close = function () { this.removeAttribute("open"); };
  Element.prototype.setPointerCapture = () => {};
});
afterEach(() => {
  cleanup();
  localStorage.clear();
});

const zero = { input: 0, output: 0, cacheCreation: 0, cacheRead: 0 };
const acc = (name: string, platforms: AccountSummary["platforms"], five: number | null, kind: AccountSummary["kind"] = "claude") =>
  ({
    name, kind, email: `${name}@x.com`, paths: [], platforms,
    usage: { fiveHour: zero, sevenDay: zero } as unknown as AccountSummary["usage"],
    rateLimits: five === null ? null : { fiveHour: { usedPercentage: five, resetsAt: 0 }, sevenDay: null, updatedMs: 0 },
  }) as AccountSummary;

test("사용량은 Windows와 WSL을 나눠 보이고 이메일은 설명 글에만 둔다", () => {
  const onOpen = vi.fn();
  const { container } = render(<UsageBar usages={[acc("a", ["windows"], 42), acc("b", ["windows", "wsl"], 70), acc("c", ["wsl"], null, "codex")]} onOpen={onOpen} />);
  const envs = [...container.querySelectorAll(".use-env")];
  expect(envs.map((e) => e.querySelector(".use-tag")!.textContent)).toEqual(["Windows", "WSL"]);
  expect(envs.map((e) => e.querySelectorAll(".use-acc").length)).toEqual([2, 2]);
  expect(envs.map((e) => e.querySelector(".use-min")!.textContent)).toEqual(["5h 70%", "5h 70%"]); // 좁을 때: 환경마다 최댓값
  expect(envs[1].textContent).toContain("Codex—"); // 받은 적 없으면 수치를 만들지 않는다
  expect(container.textContent).not.toContain("@x.com");
  expect(container.querySelector(".use-acc")!.getAttribute("title")).toContain("a@x.com");
  fireEvent.click(screen.getByRole("button"));
  expect(onOpen).toHaveBeenCalled();
});

test("사용량 막대는 받은 수치만 그리고 80%부터 색을 바꾸며, 계정이 많으면 표시한다", () => {
  const { container, rerender } = render(<UsageBar usages={[acc("a", ["windows"], 42), acc("b", ["windows"], 81), acc("c", ["wsl"], null)]} onOpen={() => {}} />);
  const bars = [...container.querySelectorAll<HTMLElement>(".use-bar > i")];
  expect(bars.map((b) => [b.style.width, b.className])).toEqual([["42%", ""], ["81%", "high"]]);
  expect(container.querySelector(".use")!.classList.contains("many")).toBe(false);
  rerender(<UsageBar usages={["a", "b", "c", "d"].map((n) => acc(n, ["windows"], 10))} onOpen={() => {}} />);
  expect(container.querySelector(".use")!.classList.contains("many")).toBe(true);
});

test("아래 상태 줄: 설치할 업데이트가 있을 때만 업데이트 단추를 보인다", () => {
  const on = { onOpenAccounts: vi.fn(), onPhone: vi.fn(), onSettings: vi.fn(), onUpdate: vi.fn() };
  const { rerender } = render(<StatusBar usages={[]} mobileActive={false} {...on} />);
  expect(screen.queryByRole("button", { name: /업데이트/ })).toBeNull();
  rerender(<StatusBar usages={[]} mobileActive={false} update="9.9.9" {...on} />);
  fireEvent.click(screen.getByRole("button", { name: "업데이트 v9.9.9" }));
  expect(on.onUpdate).toHaveBeenCalledOnce();
});

test("아래 상태 줄: 사용량과 휴대폰·설정. 계정이 없어도 단추 둘은 보인다", () => {
  const on = { onOpenAccounts: vi.fn(), onPhone: vi.fn(), onSettings: vi.fn() };
  render(<StatusBar usages={[]} mobileActive={false} {...on} />);
  expect(screen.getAllByRole("button").map((b) => b.textContent)).toEqual(["휴대폰", "설정"]);
  fireEvent.click(screen.getByRole("button", { name: "휴대폰 연결" }));
  fireEvent.click(screen.getByRole("button", { name: "설정 (Ctrl+,)" }));
  expect([on.onPhone.mock.calls.length, on.onSettings.mock.calls.length]).toEqual([1, 1]);
  cleanup();
  render(<StatusBar usages={[acc("a", ["windows"], 42)]} mobileActive {...on} />);
  expect(screen.getByRole("button", { name: "휴대폰 연결 · 켜짐" }).classList.contains("live")).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: "계정 사용량 패널 열기" }));
  expect(on.onOpenAccounts).toHaveBeenCalledTimes(1);
});

test("패널의 ✕는 패널만 닫고 휴지통은 세션을 지운다", () => {
  const none = () => {};
  const onDelete = vi.fn();
  const onClosePane = vi.fn();
  const onDragStart = vi.fn();
  render(
    <SessionPanel project={project} session={session} shell="PowerShell" hidden={false} busy={false} focused
      onDragStart={onDragStart} onStart={none} onExited={none} onRestart={none} onDelete={onDelete} onApprove={none} onClosePane={onClosePane} />,
  );
  const names = [...document.querySelectorAll(".ph button")].map((b) => b.getAttribute("aria-label"));
  expect(names.slice(-2)).toEqual(["세션 삭제", "패널 닫기"]);
  fireEvent.click(screen.getByRole("button", { name: "패널 닫기" }));
  expect(onClosePane).toHaveBeenCalledTimes(1);
  expect(onDelete).not.toHaveBeenCalled();
  expect(screen.getByRole("button", { name: "패널 닫기" }).title).toContain("세션은 계속 실행");
});

const node = (id: string, agent: WfNode["agent"]): WfNode => ({ id, title: id, agent }) as WfNode;
const run = (over: Partial<WorkflowRun> = {}): WorkflowRun =>
  ({
    key: "g:1", round: 1, nodeState: {}, sessions: ["s1", "s2"],
    workflow: { name: "수정", maxRounds: 3, nodes: [node("a", "claude"), node("u", "user"), node("b", "codex")], edges: [{ from: "a", to: "u" }, { from: "u", to: "b" }] },
    ...over,
  }) as unknown as WorkflowRun;

test("사용자 확인 차례: 앞 단계가 끝난 사용자 단계만, 멈춘 Run은 한 건, 옛 조합은 빼고 센다", () => {
  expect(workflowTurns([run()])).toEqual([]);
  expect(workflowTurns([run({ nodeState: { a: "done" } })]).map((t) => [t.nodeId, t.text])).toEqual([["u", "2단계 확인 차례"]]);
  expect(workflowTurns([run({ nodeState: { u: "ask" } })])).toEqual([]); // 앞 단계 전의 보고는 확인할 수 없다
  expect(workflowTurns([run({ nodeState: { a: "done", u: "done" } })])).toEqual([]);
  expect(workflowTurns([run({ nodeState: { a: "done" }, hold: true } as Partial<WorkflowRun>)]).map((t) => t.nodeId)).toEqual([null]);
  expect(workflowTurns([run({ nodeState: { a: "done" }, sessions: ["s1"] })])).toEqual([]);
});

const session: SessionRecord = { id: "s1", projectId: "p1", name: "클로드", shell: "pwsh", agent: "claude", customCommand: "" };
const project: Project = { id: "p1", name: "알파", path: "C:\\a", kind: "git", defaultShell: "pwsh", defaultAgent: "codex", worktree: false };

test("확인 필요 목록은 승인 대기 → 워크플로 → 종료 순이고 승인 단추가 없다", () => {
  const onOpenRun = vi.fn();
  const onOpenRoom = vi.fn();
  render(
    <NeedList
      items={[{ session, kind: "waiting", text: "승인 대기" }, { session: { ...session, id: "s2", name: "둘째" }, kind: "exited", text: "종료 (코드 1)" }]}
      turns={workflowTurns([run({ nodeState: { a: "done" } })])}
      onOpenSession={() => {}}
      onOpenRun={onOpenRun}
      asks={[{ room: { id: "r1", name: "결제 팀" }, message: { seq: 3, name: "구현이" } }] as unknown as ChatAsk[]}
      onOpenRoom={onOpenRoom}
      onClose={() => {}}
    />,
  );
  const rows = screen.getAllByRole("button");
  expect(rows.map((r) => r.querySelector(".need-name")!.textContent)).toEqual(["클로드", "결제 팀", "수정", "둘째"]);
  fireEvent.click(rows[1]);
  expect(onOpenRoom).toHaveBeenCalledWith("r1");
  fireEvent.click(rows[2]);
  expect(onOpenRun).toHaveBeenCalledWith(expect.objectContaining({ key: "g:1" }));
});

test("경로와 셸은 이름을 눌러 여는 정보 카드에 있고, Esc는 카드만 닫고 터미널로 새지 않는다", () => {
  const none = () => {};
  render(
    <SessionPanel project={project} session={session} shell="PowerShell" hidden={false} busy={false} focused
      onDragStart={none} onStart={none} onExited={none} onRestart={none} onDelete={none} onApprove={none} onClosePane={none} />,
  );
  const name = screen.getByRole("button", { name: "클로드" });
  expect(name.classList.contains("name")).toBe(true); // 화면 시험(control.sh)이 쓰는 이름
  expect(name.title).toContain("C:\\a");
  expect(screen.queryByRole("group", { name: "클로드 정보" })).toBeNull();
  fireEvent.click(name);
  expect(screen.getByRole("group", { name: "클로드 정보" }).textContent).toContain("C:\\a");
  const leaked = vi.fn();
  document.body.addEventListener("keydown", leaked);
  fireEvent.keyDown(document.body, { key: "Escape" });
  document.body.removeEventListener("keydown", leaked);
  expect(leaked).not.toHaveBeenCalled();
  expect(screen.queryByRole("group", { name: "클로드 정보" })).toBeNull();
  // 찾기 창이 위에 떠 있으면 Esc는 그 창의 것이다
  fireEvent.click(name);
  const over = document.body.appendChild(document.createElement("dialog"));
  over.setAttribute("open", "");
  expect(fireEvent.keyDown(over, { key: "Escape" })).toBe(true);
  expect(screen.getByRole("group", { name: "클로드 정보" })).toBeTruthy();
  over.remove();
  fireEvent.pointerDown(document.body);
  expect(screen.queryByRole("group", { name: "클로드 정보" })).toBeNull();
});

test("사이드바 폭: 220~420으로 자르고 저장하며, 끄는 중 사라져도 터미널 맞춤이 풀린다", () => {
  localStorage.setItem("lmux.sidebarWidth", "9999");
  expect(loadSideWidth()).toBe(420);
  localStorage.setItem("lmux.sidebarWidth", "abc");
  expect(loadSideWidth()).toBe(268);
  const onWidth = vi.fn();
  const view = render(<SidebarGrip width={415} onWidth={onWidth} />);
  const grip = screen.getByRole("separator");
  fireEvent.keyDown(grip, { key: "ArrowRight" });
  expect(onWidth).toHaveBeenLastCalledWith(420);
  expect(localStorage.getItem("lmux.sidebarWidth")).toBe("420");
  fireEvent.pointerDown(grip, { button: 0, clientX: 0 });
  expect(fitHeld()).toBe(true);
  view.unmount();
  expect(fitHeld()).toBe(false);
  releaseFit(); // 남은 멈춤이 있어도 다음 시험에 이어지지 않게
});
