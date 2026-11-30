// @vitest-environment jsdom
import { render, screen, cleanup } from "@testing-library/react";
import { describe, test, expect, afterEach } from "vitest";
import AccountsPanel, { formatTokens, computeBar } from "./AccountsPanel";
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

describe("computeBar", () => {
  test("returns pct and label when estimated=false and usage within limit", () => {
    const result = computeBar(100_000, 500_000, false);
    expect(result.pct).toBe(20);
    expect(result.label).toContain("20%");
    expect(result.showBar).toBe(true);
  });

  test("does not cap pct at 100 when usage exceeds limit and estimated=false", () => {
    const result = computeBar(600_000, 500_000, false);
    expect(result.pct).toBeGreaterThan(100);
    expect(result.barWidth).toBe(100);
  });

  test("hides bar and percentage when estimated=true", () => {
    const result = computeBar(82_300_000, 500_000, true);
    expect(result.showBar).toBe(false);
    expect(result.label).not.toContain("%");
    expect(result.label).toContain("82.3M");
  });

  test("shows only usage when estimated=true regardless of limit", () => {
    const result = computeBar(486_000_000, 2_500_000, true);
    expect(result.showBar).toBe(false);
    expect(result.pct).toBeNull();
  });
});

function makeUsage(overrides: Partial<AccountSummary> = {}): AccountSummary {
  return {
    name: "기본 계정",
    paths: ["C:\\Users\\test\\.claude"],
    limits: { fiveHour: 500_000, weekly: 2_500_000, estimated: true },
    usage: {
      today: { input: 936, output: 730_000, cacheRead: 96_700_000, cacheCreation: 0 },
      fiveHour: { input: 500_000, output: 100_000, cacheRead: 81_700_000, cacheCreation: 0 },
      sevenDay: { input: 2_000_000, output: 500_000, cacheRead: 483_500_000, cacheCreation: 0 },
    },
    ...overrides,
  };
}

describe("AccountsPanel", () => {
  afterEach(() => cleanup());

  test("does not show percentage when limits are estimated", () => {
    render(
      <AccountsPanel
        usages={[makeUsage()]}
        tickSecs={25}
        onClose={() => {}}
        onRefresh={() => {}}
      />
    );
    expect(screen.queryByText(/100%/)).toBeNull();
  });

  test("shows usage amount label even when limits are estimated", () => {
    render(
      <AccountsPanel
        usages={[makeUsage()]}
        tickSecs={25}
        onClose={() => {}}
        onRefresh={() => {}}
      />
    );
    expect(screen.getAllByText(/5시간/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/주간/).length).toBeGreaterThan(0);
  });

  test("shows percentage when limits are not estimated and within limit", () => {
    const acc = makeUsage({
      limits: { fiveHour: 500_000, weekly: 2_500_000, estimated: false },
      usage: {
        today: { input: 100, output: 1_000, cacheRead: 0, cacheCreation: 0 },
        fiveHour: { input: 60_000, output: 10_000, cacheRead: 0, cacheCreation: 0 },
        sevenDay: { input: 100_000, output: 20_000, cacheRead: 0, cacheCreation: 0 },
      },
    });
    render(
      <AccountsPanel
        usages={[acc]}
        tickSecs={25}
        onClose={() => {}}
        onRefresh={() => {}}
      />
    );
    // total5h = input(60k) + cacheCreation(0) + cacheRead(0) = 60k → 60k/500k = 12%
    expect(screen.getByText(/12%/)).toBeTruthy();
  });
});
