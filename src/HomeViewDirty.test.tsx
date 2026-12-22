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

test("저장하지 않은 노트가 있으면 설정에서 워크플로를 꺼도 편집기가 남고, 저장하면 사라진다", () => {
  const onDirtyChange = vi.fn();
  const props = {
    state: { projects: [], sessions: [], groups: [], layout: null, savedLayouts: [] },
    runs: {}, hooks: {}, stalls: {}, workflowRuns: [], onReload: () => {}, onOpenTerminal: () => {}, onDirtyChange,
  };
  const { rerender } = render(<HomeView {...props} />);
  fireEvent.click(screen.getByRole("tab", { name: "옵시디언" }));
  fireEvent.click(screen.getByText("쓰기"));
  expect(onDirtyChange).toHaveBeenLastCalledWith(true);
  rerender(<HomeView {...props} workflowEnabled={false} hidden />);
  expect(screen.getByText("쓰기")).toBeTruthy();
  fireEvent.click(screen.getByText("저장"));
  expect(screen.queryByText("쓰기")).toBeNull();
});
