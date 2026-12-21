// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { WorkflowEditor } from "./WorkflowEditor";

vi.mock("@tauri-apps/api/core", () => ({ invoke: () => Promise.resolve([]) }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: () => Promise.resolve(null) }));
afterEach(() => cleanup());

const nd = (id: string) => ({ id, title: id, agent: "claude" as const, model: "", account: "", skills: [], readonly: false, prompt: "", x: 0, y: 0 });

test("포트를 끄는 중 언마운트되면 window 키 리스너를 남기지 않는다", () => {
  const add = vi.spyOn(window, "addEventListener");
  const remove = vi.spyOn(window, "removeEventListener");
  const w = { id: "w", name: "w", env: "WSL" as const, maxRounds: 3, nodes: [nd("a"), nd("b")], edges: [], imported: false };
  const { unmount } = render(<WorkflowEditor workflow={w} onChange={() => {}} />);
  fireEvent.pointerDown(screen.getAllByRole("button", { name: /연결 시작/ })[0], { pointerId: 1, clientX: 1, clientY: 1 });
  const added = add.mock.calls.filter((c) => c[0] === "keydown").map((c) => c[1]);
  expect(added.length).toBeGreaterThan(0);
  unmount();
  for (const h of added) expect(remove.mock.calls.some((c) => c[0] === "keydown" && c[1] === h)).toBe(true);
});
