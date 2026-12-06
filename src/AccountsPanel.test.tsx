// @vitest-environment jsdom
import { render, screen, cleanup, fireEvent, waitFor } from "@testing-library/react";
import { describe, test, it, expect, afterEach, vi } from "vitest";
import AccountsPanel, { UsageCluster, formatTokens, windowTotal, rateBar, resetText, resetLeft, resetAtText, ageText } from "./AccountsPanel";
import type { AccountSummary } from "./api";

describe("formatTokens", () => {
  test("formats millions", () => expect(formatTokens(1_800_000)).toBe("1.8M"));
  test("formats thousands", () => expect(formatTokens(212_000)).toBe("212K"));
  test("formats small", () => expect(formatTokens(500)).toBe("500"));
  test("formats zero", () => expect(formatTokens(0)).toBe("0"));
  test("rounds millions to 1dp", () => expect(formatTokens(2_500_000)).toBe("2.5M"));
  test("rounds thousands to integer", () => expect(formatTokens(1_500)).toBe("2K"));
  test("large K rounds to M boundary", () => expect(formatTokens(999_500)).toBe("1.0M"));
});

describe("windowTotal", () => {
  test("캐시 읽기는 사용량에 넣지 않는다", () => {
    expect(windowTotal({ input: 10, output: 20, cacheCreation: 30, cacheRead: 179_000_000 })).toBe(60);
  });
});

describe("rateBar", () => {
  test("Claude가 준 사용률을 그대로 보인다(반올림, 막대는 100%에서 멈춤)", () => {
    expect(rateBar({ usedPercentage: 23.5, resetsAt: 1 })).toEqual({ text: "24%", width: 24 });
    expect(rateBar({ usedPercentage: 100, resetsAt: 1 })).toEqual({ text: "100%", width: 100 });
  });
  test("값이 없으면 퍼센트를 만들지 않는다", () => {
    expect(rateBar(null)).toBeNull();
    expect(rateBar(undefined)).toBeNull();
  });
});

describe("resetText", () => {
  const now = 1_000_000_000_000;
  const at = (seconds: number) => now / 1000 + seconds;
  test("남은 시간을 읽기 쉽게", () => {
    expect(resetText(at(2 * 3600 + 10 * 60), now)).toBe("2시간 10분 후 초기화");
    expect(resetText(at(45 * 60), now)).toBe("45분 후 초기화");
    expect(resetText(at(26 * 3600), now)).toBe("1일 2시간 후 초기화");
    expect(resetText(at(20), now)).toBe("곧 초기화");
  });
  test("지난 시각은 표시하지 않는다", () => expect(resetText(at(-5), now)).toBe(""));
});

describe("ageText", () => {
  const now = 1_000_000_000_000;
  test("받은 지 얼마나 됐는지", () => {
    expect(ageText(now - 20_000, now)).toBe("방금");
    expect(ageText(now - 12 * 60_000, now)).toBe("12분 전 기준");
    expect(ageText(now - 3 * 3_600_000, now)).toBe("3시간 전 기준");
  });
});

function makeUsage(overrides: Partial<AccountSummary> = {}): AccountSummary {
  const soon = Date.now() / 1000 + 2 * 3600;
  return {
    name: "기본 계정",
    kind: "claude" as const,
    platforms: ["windows"],
    email: null,
    paths: ["C:\\Users\\test\\.claude"],
    rateLimits: {
      fiveHour: { usedPercentage: 23.5, resetsAt: soon },
      sevenDay: { usedPercentage: 41, resetsAt: soon + 86400 },
      updatedMs: Date.now() - 12 * 60_000,
    },
    usage: {
      today: { input: 936, output: 730_000, cacheRead: 96_700_000, cacheCreation: 0 },
      fiveHour: { input: 500_000, output: 100_000, cacheRead: 81_700_000, cacheCreation: 0 },
      sevenDay: { input: 2_000_000, output: 500_000, cacheRead: 483_500_000, cacheCreation: 0 },
    },
    ...overrides,
  };
}

const show = (acc: AccountSummary) =>
  render(<AccountsPanel usages={[acc]} tickSecs={25} onClose={() => {}} onRefresh={() => {}} />);

describe("AccountsPanel", () => {
  afterEach(() => cleanup());

  test("Claude가 알려 준 5시간·주간 사용률과 초기화 시각을 보인다", () => {
    show(makeUsage());
    expect(screen.getByText(/24%/)).toBeTruthy();
    expect(screen.getByText(/41%/)).toBeTruthy();
    expect(screen.getAllByText(/에 초기화/).length).toBe(2);
    expect(screen.getByText(/12분 전 기준/)).toBeTruthy();
  });

  test("한도를 받은 적이 없으면 안내하고, 로그 토큰은 그대로 보인다", () => {
    show(makeUsage({ rateLimits: null }));
    expect(screen.getByText(/한도 정보 없음/)).toBeTruthy();
    expect(screen.queryByText(/%/)).toBeNull();
    // input 500k + output 100k = 600K (캐시 읽기 제외)
    expect(screen.getAllByText(/600K 토큰/).length).toBe(1);
  });

  test("한쪽 창만 오면 그 창만 보인다", () => {
    const base = makeUsage();
    show(makeUsage({ rateLimits: { ...base.rateLimits!, sevenDay: null } }));
    expect(screen.getByText(/24%/)).toBeTruthy();
    expect(screen.queryByText(/41%/)).toBeNull();
    expect(screen.getByText("정보 없음")).toBeTruthy();
  });

  test("설정에서 입력받던 한도 문구가 없다", () => {
    show(makeUsage());
    expect(screen.queryByText(/한도 미설정/)).toBeNull();
    expect(screen.queryByText(/추정 한도/)).toBeNull();
  });
});

describe("resetLeft", () => {
  const now = 1_000_000_000_000;
  const at = (s: number) => now / 1000 + s;
  test("남은 시간만 짧게 말한다", () => {
    expect(resetLeft(at(4 * 86400 + 20 * 3600), now)).toBe("4일 20시간");
    expect(resetLeft(at(4 * 3600 + 35 * 60), now)).toBe("4시간 35분");
    expect(resetLeft(at(35 * 60), now)).toBe("35분");
    expect(resetLeft(at(20), now)).toBe("곧");
    expect(resetLeft(at(-5), now)).toBe("");
    expect(resetLeft(at(0.4), now)).toBe("곧"); // 1초 미만도 곧
    expect(resetLeft(Number.NaN, now)).toBe("");
  });
});

describe("resetAtText", () => {
  test("오늘이 아니면 날짜를 앞에 붙인다", () => {
    const now = new Date(2026, 11, 1, 10, 0).getTime();
    const sameDay = new Date(2026, 11, 1, 15, 5).getTime() / 1000;
    const later = new Date(2026, 11, 8, 0, 30).getTime() / 1000;
    expect(resetAtText(sameDay, now)).toBe("오후 3:05에 초기화");
    expect(resetAtText(later, now)).toBe("12/8 오전 12:30에 초기화");
    expect(resetAtText(1e18, now)).toBe(""); // 잘못된 날짜
  });
});

describe("UsageCluster", () => {
  afterEach(() => cleanup());
  const soon = Date.now() / 1000;
  const claude = (name: string, email: string | null) =>
    makeUsage({
      name,
      email,
      rateLimits: {
        fiveHour: { usedPercentage: 2, resetsAt: soon + 4 * 3600 + 35 * 60 + 30 },
        sevenDay: { usedPercentage: 25, resetsAt: soon + 4 * 86400 + 20 * 3600 + 30 },
        updatedMs: Date.now(),
      },
    });

  test("계정마다 이름·이메일·5시간/주간 사용량·남은 시간을 모두 보인다", () => {
    const codex = makeUsage({
      name: "Codex",
      kind: "codex",
      email: "c@x.com",
      rateLimits: { fiveHour: null, sevenDay: { usedPercentage: 2, resetsAt: soon + 6 * 86400 + 21 * 3600 + 30 }, updatedMs: Date.now() },
    });
    render(
      <UsageCluster
        usages={[claude("기본 계정", "a@x.com"), claude("WSL:Ubuntu/user", "b@x.com"), codex]}
        tickSecs={21}
        onOpen={() => {}}
      />,
    );
    for (const s of ["a@x.com", "b@x.com", "c@x.com"]) {
      expect(screen.getByText(s)).toBeTruthy();
    }
    expect(screen.getAllByText("Claude").length).toBe(2);
    expect(screen.getByText("Codex")).toBeTruthy();
    expect(screen.getAllByText("4시간 35분").length).toBe(2);
    expect(screen.getAllByText("4일 20시간").length).toBe(2);
    expect(screen.getAllByText("6일 21시간").length).toBe(1);
    expect(screen.getAllByText("5h").length).toBe(2); // Codex는 주간만 준다
    expect(screen.getAllByText("7d").length).toBe(3);
  });

  test("한도를 받은 적 없는 계정은 이메일과 함께 —로 보인다", () => {
    render(
      <UsageCluster
        usages={[claude("기본 계정", "a@x.com"), makeUsage({ name: "WSL", email: null, rateLimits: null })]}
        tickSecs={5}
        onOpen={() => {}}
      />,
    );
    expect(screen.getByText("a@x.com")).toBeTruthy();
    expect(screen.getByText("—")).toBeTruthy();
  });
});

describe("AccountsPanel Codex", () => {
  afterEach(() => cleanup());
  const noop = () => {};
  test("주간 한도만 받은 Codex는 5시간 줄 없이 주간만 보인다", () => {
    const soon = Date.now() / 1000 + 3 * 86400;
    const codex = makeUsage({
      name: "Codex",
      kind: "codex",
      rateLimits: { fiveHour: null, sevenDay: { usedPercentage: 25, resetsAt: soon }, updatedMs: Date.now() },
    });
    render(<AccountsPanel usages={[codex]} tickSecs={5} onClose={noop} onRefresh={noop} />);
    expect(screen.queryByText("5시간 사용량")).toBeNull();
    expect(screen.getByText("주간 사용량")).not.toBeNull();
  });
  test("아직 기록이 없는 Codex도 5시간 줄은 만들지 않는다", () => {
    const codex = makeUsage({ name: "Codex", kind: "codex", rateLimits: null });
    render(<AccountsPanel usages={[codex]} tickSecs={5} onClose={noop} onRefresh={noop} />);
    expect(screen.queryByText("5시간 사용량")).toBeNull();
    expect(screen.getByText("주간 사용량")).not.toBeNull();
  });
});

describe("LiveUsageCluster", () => {
  it("카운트다운을 스스로 센다(부모를 다시 그리지 않아도 줄어든다)", async () => {
    vi.useFakeTimers();
    const { LiveUsageCluster } = await import("./AccountsPanel");
    const { act } = await import("@testing-library/react");
    const { container } = render(<LiveUsageCluster usages={[]} tickAt={Date.now()} onOpen={() => {}} />);
    expect(container.textContent).toContain("30초");
    act(() => {
      vi.advanceTimersByTime(5000);
    });
    expect(container.textContent).toContain("25초");
    vi.useRealTimers();
  });
});

describe("갱신 주기", () => {
  it("설정한 주기로 카운트다운과 선택값이 바뀐다", async () => {
    const { LiveAccountsPanel } = await import("./AccountsPanel");
    const { setTerminalPrefs } = await import("./terminalPrefs");
    const { DEFAULT_SETTINGS } = await import("./api");
    setTerminalPrefs({ ...DEFAULT_SETTINGS, usageRefreshSecs: 300 });
    const { container } = render(<LiveAccountsPanel usages={[]} tickAt={Date.now()} onClose={() => {}} onRefresh={() => {}} />);
    expect(container.textContent).toContain("300초 후 갱신");
    expect((screen.getByLabelText("갱신 주기") as HTMLSelectElement).value).toBe("300");
    setTerminalPrefs(DEFAULT_SETTINGS);
    cleanup();
  });
});

describe("지금 갱신", () => {
  it("마지막 갱신 시각은 현재 시각이 아니라 갱신한 시각이다", async () => {
    const { LiveAccountsPanel } = await import("./AccountsPanel");
    const at = new Date(2026, 11, 6, 16, 12, 48).getTime();
    const { container } = render(<LiveAccountsPanel usages={[]} tickAt={at} onClose={() => {}} onRefresh={() => {}} />);
    expect(container.textContent).toContain("마지막 갱신 16:12:48");
    cleanup();
  });

  it("누르면 끝날 때까지 갱신 중으로 보이고 한 번만 실행한다", async () => {
    let done!: () => void;
    const onRefresh = vi.fn(() => new Promise<void>((r) => (done = r)));
    render(<AccountsPanel usages={[]} tickSecs={5} onClose={() => {}} onRefresh={onRefresh} />);
    fireEvent.click(screen.getByLabelText("지금 갱신"));
    fireEvent.click(screen.getByLabelText("지금 갱신"));
    expect(screen.getByLabelText("지금 갱신").textContent).toContain("갱신 중…");
    expect(onRefresh).toHaveBeenCalledTimes(1);
    done();
    await waitFor(() => expect(screen.getByLabelText("지금 갱신").textContent).toContain("지금 갱신"));
    cleanup();
  });
});

describe("usagesFor", () => {
  const w = makeUsage({ name: "w", platforms: ["windows"] });
  const l = makeUsage({ name: "l", platforms: ["wsl"] });
  const both = makeUsage({ name: "b", platforms: ["windows", "wsl"] });
  const names = (u: AccountSummary[]) => u.map((x) => x.name + ":" + x.platforms.join("+"));
  test("세션이 없으면 전부, WSL만이면 WSL만, Windows만이면 Windows만, 둘 다면 둘 다", async () => {
    const { usagesFor } = await import("./AccountsPanel");
    const all = [w, l, both];
    expect(usagesFor(all, []).length).toBe(3);
    expect(names(usagesFor(all, [{ shell: "wsl:Ubuntu" }]))).toEqual(["l:wsl", "b:wsl"]);
    expect(names(usagesFor(all, [{ shell: "powershell" }]))).toEqual(["w:windows", "b:windows"]);
    expect(names(usagesFor(all, [{ shell: "powershell" }, { shell: "wsl:Ubuntu" }]))).toEqual(["w:windows", "l:wsl", "b:windows+wsl"]);
  });
});
