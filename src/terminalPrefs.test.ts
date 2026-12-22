import { expect, test, vi } from "vitest";
import { DEFAULT_SETTINGS } from "./api";
import { getTerminalPrefs, setTerminalPrefs, subscribeTerminalPrefs } from "./terminalPrefs";

test("설정을 바꾸면 구독한 터미널에 알리고, 같은 값이면 알리지 않는다", () => {
  const seen = vi.fn();
  const off = subscribeTerminalPrefs(seen);
  setTerminalPrefs({ ...DEFAULT_SETTINGS, terminalFont: "Fira Code", terminalFontSize: 15 });
  expect(seen).toHaveBeenCalledTimes(1);
  expect(getTerminalPrefs()).toMatchObject({ terminalFont: "Fira Code", terminalFontSize: 15 });
  // 터미널과 상관없는 설정(테마 등)이 바뀌어도 터미널을 다시 그리지 않는다.
  setTerminalPrefs({ ...DEFAULT_SETTINGS, terminalFont: "Fira Code", terminalFontSize: 15, theme: "light" });
  expect(seen).toHaveBeenCalledTimes(1);
  off();
  setTerminalPrefs({ ...DEFAULT_SETTINGS, terminalFont: "Space Mono" });
  expect(seen).toHaveBeenCalledTimes(1);
});

test("터미널 설정만 보관한다(다른 설정이 새어 들어오지 않는다)", () => {
  setTerminalPrefs({ ...DEFAULT_SETTINGS });
  expect(Object.keys(getTerminalPrefs()).sort()).toEqual(
    ["cursorShape", "scrollbackLines", "terminalFont", "terminalFontSize", "terminalLineHeight", "webgl"],
  );
});
