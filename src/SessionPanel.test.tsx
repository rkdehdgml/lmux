// @vitest-environment jsdom
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { Project, SessionRecord } from "./api";
import { SessionPanel } from "./SessionPanel";

vi.mock("./TerminalView", () => ({ TerminalView: () => null }));
afterEach(() => cleanup());

const project: Project = { id: "p1", name: "알파", path: "C:\\a", kind: "git", defaultShell: "pwsh", defaultAgent: "codex", worktree: false };
const session: SessionRecord = { id: "s1", projectId: "p1", name: "코덱스", shell: "pwsh", agent: "codex", customCommand: "" };

function show(request: string) {
  render(
    <SessionPanel
      project={project}
      session={session}
      shell="PowerShell"
      hook={{ run: 1, live: { type: "waiting", request }, context: undefined }}
      hidden={false}
      busy={false}
      focused
      onDragStart={() => {}}
      onStart={() => {}}
      onExited={() => {}}
      onRestart={() => {}}
      onDelete={() => {}}
      onApprove={() => {}}
    />,
  );
}

test("훅이 알려 준 승인 대기에는 승인 단추가 있다", () => {
  show("tool-1");
  expect(screen.getByRole("group", { name: "승인 선택" })).not.toBeNull();
});

test("화면에서 알아낸 승인 대기(Codex)에는 승인 단추를 보이지 않는다: Lmux가 대신 답할 수 없다", () => {
  show("");
  expect(screen.queryByRole("group", { name: "승인 선택" })).toBeNull();
});
