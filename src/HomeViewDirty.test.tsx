// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { HomeView } from "./HomeView";

vi.mock("@tauri-apps/api/core", () => ({ invoke: () => Promise.resolve([]) }));
vi.mock("./SetObsidian", () => ({
  default: ({ onDirtyChange }: { onDirtyChange?: (d: boolean) => void }) => (
    <>
      <button onClick={() => onDirtyChange?.(true)}>쓰기</button>
      <button onClick={() => onDirtyChange?.(false)}>저장</button>
    </>
  ),
}));
afterEach(cleanup);

test("숨겨도 편집기는 그대로 남아 쓰던 글을 잃지 않는다", () => {
  const onDirtyChange = vi.fn();
  const props = {
    state: { projects: [], sessions: [], groups: [], layout: null, savedLayouts: [] },
    runs: {}, hooks: {}, stalls: {}, workflowRuns: [], onReload: () => {}, onOpenTerminal: () => {}, onLeave: () => {}, onDirtyChange,
  };
  const { rerender } = render(<HomeView {...props} screen="ob" />);
  const before = screen.getByText("쓰기");
  fireEvent.click(before);
  expect(onDirtyChange).toHaveBeenLastCalledWith(true);
  rerender(<HomeView {...props} screen="ob" hidden />);
  expect(screen.getByText("쓰기")).toBe(before); // 새로 그린 것이 아니라 같은 편집기다
  expect(before.closest<HTMLElement>(".home-view")!.style.display).toBe("none");
  rerender(<HomeView {...props} screen="ob" />);
  expect(screen.getByText("쓰기")).toBe(before);
});
