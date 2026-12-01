// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { NewProject } from "./NewProject";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

// jsdom에는 <dialog>의 showModal·close가 없다.
HTMLDialogElement.prototype.showModal = function () { this.setAttribute("open", ""); };
HTMLDialogElement.prototype.close = function () { this.removeAttribute("open"); };

afterEach(() => {
  cleanup();
  invoke.mockReset();
});

function setup(kind: "git" | "svn" | "folder") {
  invoke.mockImplementation((cmd: string) =>
    cmd === "project_detect"
      ? Promise.resolve({ kind, name: "repo" })
      : Promise.resolve({ id: "p1", state: {} }),
  );
  const onAdded = vi.fn();
  render(<NewProject shells={[{ id: "powershell", name: "PowerShell" } as never]} onClose={() => {}} onAdded={onAdded} />);
  fireEvent.change(screen.getByLabelText("프로젝트 폴더"), { target: { value: "D:\repo" } });
  return onAdded;
}

test("Git 폴더에서만 worktree 방식 선택이 보이고, 기본은 꺼짐", async () => {
  setup("git");
  const box = (await screen.findByLabelText(/worktree/)) as HTMLInputElement;
  expect(box.checked).toBe(false);
});

test("Git이 아니면 worktree 선택을 보이지 않는다", async () => {
  setup("svn");
  await screen.findByText("감지됨");
  expect(screen.queryByLabelText(/worktree/)).toBeNull();
});

test("체크하고 추가하면 worktree 값을 함께 보낸다", async () => {
  setup("git");
  fireEvent.click(await screen.findByLabelText(/worktree/));
  fireEvent.click(screen.getByRole("button", { name: "추가하고 세션 열기" }));
  await waitFor(() =>
    expect(invoke).toHaveBeenCalledWith("project_add", expect.objectContaining({ worktree: true })),
  );
});

test("Git이 아닌 폴더로 바꾸면 이전에 체크한 값은 보내지 않는다", async () => {
  setup("git");
  fireEvent.click(await screen.findByLabelText(/worktree/));
  invoke.mockImplementation((cmd: string) =>
    cmd === "project_detect" ? Promise.resolve({ kind: "folder", name: "x" }) : Promise.resolve({ id: "p1", state: {} }),
  );
  fireEvent.change(screen.getByLabelText("프로젝트 폴더"), { target: { value: "D:\plain" } });
  await screen.findByText("감지됨");
  fireEvent.click(screen.getByRole("button", { name: "추가하고 세션 열기" }));
  await waitFor(() =>
    expect(invoke).toHaveBeenCalledWith("project_add", expect.objectContaining({ worktree: false })),
  );
});
