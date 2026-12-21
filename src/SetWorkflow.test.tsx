// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { DEFAULT_SETTINGS } from "./api";
import SetWorkflow from "./SetWorkflow";

afterEach(cleanup);

test("설정은 사용/미사용 토글 하나뿐이다(추가·편집 UI 없음)", () => {
  const onChange = vi.fn();
  render(<SetWorkflow settings={{ ...DEFAULT_SETTINGS }} onChange={onChange} />);
  const box = screen.getByLabelText("워크플로 사용") as HTMLInputElement;
  expect(box.checked).toBe(true);
  fireEvent.click(box);
  expect(onChange).toHaveBeenCalledWith({ workflowEnabled: false });
  expect(screen.queryByText(/새 워크플로|＋/)).toBeNull();
});
