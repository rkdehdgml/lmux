import { describe, expect, it } from "vitest";
import { josa } from "./josa";

describe("josa", () => {
  it("받침이 있으면 앞의 것, 없으면 뒤의 것을 고른다", () => {
    expect(josa("확인 흐름", "을", "를")).toBe("을");
    expect(josa("일곱 단계", "을", "를")).toBe("를");
    expect(josa("나", "은", "는")).toBe("는");
  });
  it("숫자는 읽는 소리로 고르고, 뒤의 괄호·따옴표는 건너뛴다", () => {
    expect(josa("시험 (2)", "과", "와")).toBe("와");
    expect(josa("시험 (3)", "과", "와")).toBe("과");
  });
  it("소리를 알 수 없는 글자는 둘 다 적는다", () => {
    expect(josa("shop", "을", "를")).toBe("을(를)");
    expect(josa("", "이", "가")).toBe("이(가)");
  });
});
