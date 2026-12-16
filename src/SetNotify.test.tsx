// @vitest-environment jsdom
import { render, screen, cleanup, fireEvent } from "@testing-library/react";
import { vi, test, expect, afterEach } from "vitest";
import SetNotify from "./SetNotify";
import { DEFAULT_SETTINGS } from "./api";

afterEach(() => cleanup());

test("작업 중인데 출력이 없으면 알림: 켜기·끄기와 분 입력", () => {
  const onChange = vi.fn();
  render(<SetNotify settings={{ ...DEFAULT_SETTINGS, stallMinutes: 10 }} onChange={onChange} />);
  const toggle = screen.getByLabelText("출력 없음 PC") as HTMLInputElement;
  expect(toggle.checked).toBe(true);
  fireEvent.click(toggle);
  expect(onChange).toHaveBeenCalledWith({ notifyStall: false });

  const minutes = screen.getByLabelText("출력 없음 기준(분)") as HTMLInputElement;
  expect(minutes.value).toBe("10");
  fireEvent.change(minutes, { target: { value: "30" } });
  expect(onChange).toHaveBeenLastCalledWith({ stallMinutes: 30 });
  fireEvent.change(minutes, { target: { value: "999" } });
  expect(onChange).toHaveBeenLastCalledWith({ stallMinutes: 120 });
  fireEvent.change(minutes, { target: { value: "0" } });
  expect(onChange).toHaveBeenLastCalledWith({ stallMinutes: 0 });
  const calls = onChange.mock.calls.length;
  fireEvent.change(minutes, { target: { value: "" } });
  expect(minutes.value).toBe("");
  expect(onChange).toHaveBeenCalledTimes(calls); // 지우는 중인 빈 값은 저장하지 않는다
  fireEvent.blur(minutes);
  expect(minutes.value).toBe("10"); // 벗어나면 저장된 값으로 돌아온다
});
