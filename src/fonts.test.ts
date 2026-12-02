import { describe, expect, test } from "vitest";
import faces from "./fontFaces.ts?raw";
import { FONTS, fontStack, terminalOptions } from "./fonts";

describe("글꼴 목록", () => {
  test("20종 이상이고 이름이 겹치지 않으며 예전에 저장한 4종을 포함한다", () => {
    const names = FONTS.map((f) => f.name);
    expect(names.length).toBeGreaterThanOrEqual(20);
    expect(new Set(names).size).toBe(names.length);
    for (const legacy of ["JetBrains Mono", "D2Coding", "Cascadia Code", "Consolas"]) {
      expect(names).toContain(legacy);
    }
  });

  test("앱에 넣은 글꼴은 모두 글꼴 파일 import가 있다(없으면 선택해도 적용되지 않는다)", () => {
    for (const f of FONTS.filter((x) => x.slug)) {
      expect(faces, f.name).toContain(`@fontsource/${f.slug}/latin-400.css`);
    }
  });
});

describe("fontStack", () => {
  test("고른 글꼴이 맨 앞이고 한글 대체 글꼴과 monospace가 뒤따른다", () => {
    const stack = fontStack("Fira Code");
    expect(stack.startsWith('"Fira Code", ')).toBe(true);
    expect(stack).toContain('"Malgun Gothic"');
    expect(stack.endsWith("monospace")).toBe(true);
  });

  test("JetBrains Mono는 가변 글꼴 이름으로 부른다", () => {
    expect(fontStack("JetBrains Mono").startsWith('"JetBrains Mono Variable", ')).toBe(true);
  });

  test("모르는 이름이면 기본 글꼴로 돌아가 CSS에 이상한 글자가 들어가지 않는다", () => {
    expect(fontStack('x"; color: red')).toBe(fontStack("JetBrains Mono"));
    expect(fontStack("")).toBe(fontStack("JetBrains Mono"));
  });

  test("D2Coding은 한글 대체 목록에 두 번 나오지 않는다", () => {
    expect(fontStack("D2Coding").match(/D2Coding/g)?.length).toBe(1);
  });
});

describe("terminalOptions", () => {
  const base = { terminalFont: "Hack", terminalFontSize: 14, terminalLineHeight: 1.3, cursorShape: "bar" };

  test("설정값이 xterm 옵션이 된다", () => {
    expect(terminalOptions({ ...base, terminalFont: "Fira Code" })).toEqual({
      fontFamily: fontStack("Fira Code"),
      fontSize: 14,
      lineHeight: 1.3,
      cursorStyle: "bar",
    });
  });

  test("범위를 벗어난 값은 설정 화면의 범위로 맞춘다", () => {
    const o = terminalOptions({ ...base, terminalFontSize: 99, terminalLineHeight: 0.2 });
    expect([o.fontSize, o.lineHeight]).toEqual([24, 1]);
    const small = terminalOptions({ ...base, terminalFontSize: 2, terminalLineHeight: 9 });
    expect([small.fontSize, small.lineHeight]).toEqual([8, 3]);
    const nan = terminalOptions({ ...base, terminalFontSize: Number.NaN, terminalLineHeight: Number.NaN });
    expect([nan.fontSize, nan.lineHeight]).toEqual([13, 1.25]);
  });

  test("모르는 커서 모양은 블록이다", () => {
    expect(terminalOptions({ ...base, cursorShape: "zigzag" }).cursorStyle).toBe("block");
  });
});
