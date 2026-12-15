import { useEffect, useState } from "react";
import { api } from "./api";
import { setTerminalPrefs, useRefreshSecs } from "./terminalPrefs";
import type { AccountSummary, RateWindow, TokenCounts } from "./api";

export function formatTokens(n: number): string {
  if (n >= 1_000_000) return (n / 1_000_000).toFixed(1) + "M";
  if (n >= 1_000) {
    const k = Math.round(n / 1_000);
    return k >= 1_000 ? (n / 1_000_000).toFixed(1) + "M" : k + "K";
  }
  return String(n);
}

/**
 * 사용량으로 세는 토큰: 입력 + 출력 + 캐시 생성. 캐시 읽기는 같은 맥락을 요청마다 다시 읽는 값이라
 * 수십~수백 배로 부풀어 한도 비교에 맞지 않으므로 더하지 않고 따로 보여 준다.
 */
export function windowTotal(w: TokenCounts): number {
  return w.input + w.output + w.cacheCreation;
}

export type RateBar = { text: string; width: number };

/** Claude가 알려 준 사용률 그대로. 값이 없으면 `null`(퍼센트를 만들어 내지 않는다). */
export function rateBar(window: RateWindow | null | undefined): RateBar | null {
  if (!window) return null;
  const pct = Math.round(window.usedPercentage);
  return { text: `${pct}%`, width: Math.min(100, pct) };
}

/** 초기화까지 남은 시간("4시간 35분"). 이미 지났으면 빈 문자열. */
export function resetLeft(resetsAtSec: number, nowMs: number): string {
  const left = resetsAtSec - nowMs / 1000;
  if (!(left > 0)) return "";
  if (left < 60) return "곧";
  const minutes = Math.floor(left / 60);
  if (minutes < 60) return `${minutes}분`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours}시간 ${minutes % 60}분`;
  return `${Math.floor(hours / 24)}일 ${hours % 24}시간`;
}

export function resetText(resetsAtSec: number, nowMs: number): string {
  const left = resetLeft(resetsAtSec, nowMs);
  return left === "곧" ? "곧 초기화" : left && `${left} 후 초기화`;
}

/** 초기화 절대 시각. 오늘이 아니면 날짜를 붙인다("12/8 오전 3:30에 초기화"). */
export function resetAtText(resetsAtSec: number, nowMs: number = Date.now()): string {
  if (resetsAtSec <= 0) return "";
  const d = new Date(resetsAtSec * 1000);
  if (Number.isNaN(d.getTime())) return "";
  const h = d.getHours();
  const ampm = h < 12 ? "오전" : "오후";
  const h12 = h === 0 ? 12 : h > 12 ? h - 12 : h;
  const sameDay = d.toDateString() === new Date(nowMs).toDateString();
  const day = sameDay ? "" : `${d.getMonth() + 1}/${d.getDate()} `;
  return `${day}${ampm} ${h12}:${String(d.getMinutes()).padStart(2, "0")}에 초기화`;
}

/** 계정 이름: 종류 이름만 쓴다(WSL 배포판·사용자 같은 위치 정보는 `platformLabel`·툴팁이 맡는다). */
export const accountTitle = (acc: AccountSummary) => (acc.kind === "codex" ? "Codex" : "Claude");

export function platformLabel(platforms: AccountSummary["platforms"]): string {
  return platforms.map((p) => (p === "wsl" ? "WSL" : "Windows")).join(" · ");
}

/** 지금 세션이 있는 곳(Windows·WSL)의 계정만, 그 곳만 표시해서 돌려준다. 세션이 하나도 없으면 전부 보인다. */
export function usagesFor(usages: AccountSummary[], sessions: { shell: string }[]): AccountSummary[] {
  if (sessions.length === 0) return usages;
  const here = new Set(sessions.map((s) => (s.shell.startsWith("wsl:") ? "wsl" : "windows")));
  return usages.flatMap((acc) => {
    const platforms = acc.platforms.filter((p) => here.has(p));
    return platforms.length ? [{ ...acc, platforms }] : [];
  });
}

/** 값을 받은 지 얼마나 됐는지. */
export function ageText(updatedMs: number, nowMs: number): string {
  const minutes = Math.floor((nowMs - updatedMs) / 60_000);
  if (minutes < 1) return "방금";
  if (minutes < 60) return `${minutes}분 전 기준`;
  return `${Math.floor(minutes / 60)}시간 전 기준`;
}

/** 헤더의 계정별 사용량: 이름·이메일, 5시간/주간 사용률과 초기화까지 남은 시간. */
export function UsageCluster({
  usages,
  tickSecs,
  onOpen,
}: {
  usages: AccountSummary[];
  tickSecs: number;
  onOpen: () => void;
}) {
  const now = Date.now();
  return (
    <div
      className="usage-cluster"
      role="button"
      tabIndex={0}
      onClick={onOpen}
      onKeyDown={(e) => e.key === "Enter" && onOpen()}
      aria-label="계정 사용량 패널 열기"
    >
      {usages.map((acc) => {
        // 계정이 알려 준 값만 보인다. 받은 적이 없으면 "—"(추측한 수치는 보이지 않는다).
        const wins: [string, RateWindow | null | undefined][] = [
          ["5h", acc.rateLimits?.fiveHour],
          ["7d", acc.rateLimits?.sevenDay],
        ];
        const shown = wins.filter(([, w]) => rateBar(w));
        return (
          <div className="usage-acc" key={acc.name} title={acc.email ? `${acc.name} · ${acc.email}` : acc.name}>
            <div className="usage-acc-top">
              <span className="usage-label">{accountTitle(acc)}</span>
              <span className="usage-platform">{platformLabel(acc.platforms)}</span>
              {acc.email && <span className="usage-email">{acc.email}</span>}
            </div>
            <div className="usage-acc-rows">
              {shown.length === 0 && (
                <span className="usage-pct mono" title="이 계정으로 세션이 응답하면 한도가 보여요">
                  —
                </span>
              )}
              {shown.map(([label, w]) => {
                const bar = rateBar(w)!;
                return (
                  <span className="usage-win" key={label} title={resetAtText(w!.resetsAt, now)}>
                    <span className="usage-wl">{label}</span>
                    <span className="usage-mini">
                      <span style={{ width: `${bar.width}%` }} />
                    </span>
                    <span className="usage-pct mono">{bar.text}</span>
                    <span className="usage-reset">{resetLeft(w!.resetsAt, now)}</span>
                  </span>
                );
              })}
            </div>
          </div>
        );
      })}
      <span className="usage-tick mono">· {tickSecs}초</span>
    </div>
  );
}

type Props = {
  /** 카드 아래에 붙는 영역(Claude 계정 전환). */
  children?: React.ReactNode;
  usages: AccountSummary[];
  tickSecs: number;
  onClose: () => void;
  /** 끝날 때까지 단추에 "갱신 중…"을 보인다. */
  onRefresh: () => void | Promise<void>;
  /** 마지막 갱신 시각(ms). 없으면 지금. */
  tickAt?: number;
};

/** 저장에 실패하면 선택값과 실제 주기는 이전 그대로다. */
async function saveRefreshSecs(usageRefreshSecs: number) {
  try {
    const next = { ...(await api.getSettings()), usageRefreshSecs };
    await api.saveSettings(next);
    setTerminalPrefs(next);
  } catch (error) {
    console.warn("갱신 주기를 저장하지 못했어요", error);
  }
}

export default function AccountsPanel({ usages, tickSecs, onClose, onRefresh, tickAt, children }: Props) {
  const refreshSecs = useRefreshSecs();
  const [refreshing, setRefreshing] = useState(false);
  const refresh = async () => {
    setRefreshing(true);
    try {
      await onRefresh();
    } finally {
      setRefreshing(false);
    }
  };
  const now = new Date(tickAt ?? Date.now());
  const hh = String(now.getHours()).padStart(2, "0");
  const mm = String(now.getMinutes()).padStart(2, "0");
  const ss = String(now.getSeconds()).padStart(2, "0");

  return (
    <div className="accounts-overlay" role="dialog" aria-modal="true" aria-label="계정 · 사용량">
      <div className="accounts-panel">
        <div className="accounts-header">
          <div className="accounts-title-block">
            <h1 className="accounts-title">계정 · 사용량</h1>
            <p className="accounts-subtitle muted">
              각 CLI가 남긴 로컬 로그로 계산해요. 계정은 설정 폴더 단위로 등록돼요.
            </p>
          </div>
          <span className="accounts-tick mono muted">
            마지막 갱신 {hh}:{mm}:{ss} · {tickSecs}초 후 갱신
          </span>
          <button className="btn" onClick={refresh} disabled={refreshing} aria-label="지금 갱신">
            <svg className="icon" viewBox="0 0 24 24" aria-hidden="true">
              <path d="M20 11a8 8 0 1 0-2.3 5.7" />
              <path d="M20 4v7h-7" />
            </svg>
            {refreshing ? "갱신 중…" : "지금 갱신"}
          </button>
          <button className="btn accounts-close" onClick={onClose} aria-label="닫기">
            <svg className="icon" viewBox="0 0 24 24" aria-hidden="true">
              <path d="M18 6 6 18M6 6l12 12" />
            </svg>
          </button>
        </div>

        <div className="accounts-grid">
          {usages.map((acc) => {
            const rates = acc.rateLimits;
            const windows: [string, RateWindow | null | undefined, TokenCounts][] = [
              ["5시간", rates?.fiveHour, acc.usage.fiveHour],
              ["주간", rates?.sevenDay, acc.usage.sevenDay],
            ];
            // Codex는 요금제에 따라 주간 한도만 준다(5시간 창 없음): 받은 창만 보이고, 받은 적이 없으면 주간만 자리 표시한다.
            const shownWindows =
              acc.kind === "codex" ? windows.filter(([label, w]) => w || (!rates && label === "주간")) : windows;
            const avatarChar = accountTitle(acc).charAt(0);

            return (
              <section className="acc-card" key={acc.name}>
                <div className="acc-card-top">
                  <div className="acc-avatar">{avatarChar}</div>
                  <div className="acc-name-block">
                    <h2 className="acc-name">{accountTitle(acc)}</h2>
                    <div className="acc-sub muted">
                      {acc.email ? `${acc.email} · ` : ""}
                      {platformLabel(acc.platforms)}
                      {rates ? ` · ${ageText(rates.updatedMs, Date.now())}` : ""}
                    </div>
                  </div>
                </div>

                {acc.paths.length > 0 && (
                  <div className="acc-paths mono muted">{acc.paths.join("\n")}</div>
                )}

                {!rates && (
                  <p className="acc-hint muted">
                    {acc.kind === "codex"
                      ? "한도 정보 없음 — Codex로 한 번 작업하면 세션 기록에서 사용률을 읽어 여기 보여요."
                      : "한도 정보 없음 — 이 계정으로 Lmux에서 Claude 세션을 열고 응답을 받으면 Claude가 알려 주는 사용률이 여기 보여요."}
                  </p>
                )}

                {shownWindows.map(([label, window, tokens]) => {
                  const bar = rateBar(window);
                  return (
                    <div className="acc-bar-row" key={label}>
                      <div className="row">
                        <span>{label} 사용량</span>
                        <span className="mono">
                          {bar
                            ? `${bar.text} · ${resetAtText(window!.resetsAt)}`
                            : rates
                              ? "정보 없음"
                              : "—"}
                        </span>
                      </div>
                      {bar && (
                        <div className="bar">
                          <span style={{ width: `${bar.width}%`, background: "var(--bar-fill, #5B9DFF)" }} />
                        </div>
                      )}
                      <div className="acc-tokens muted">
                        이 PC 로그 {formatTokens(windowTotal(tokens))} 토큰 (캐시 읽기 제외)
                      </div>
                    </div>
                  );
                })}

                <div className="acc-stats">
                  <div className="acc-stat">
                    <div className="muted">오늘 입력</div>
                    <div className="mono acc-stat-val">{formatTokens(acc.usage.today.input)}</div>
                  </div>
                  <div className="acc-stat">
                    <div className="muted">오늘 출력</div>
                    <div className="mono acc-stat-val">{formatTokens(acc.usage.today.output)}</div>
                  </div>
                  <div className="acc-stat">
                    <div className="muted">캐시 읽기</div>
                    <div className="mono acc-stat-val">
                      {formatTokens(acc.usage.today.cacheRead)}
                    </div>
                  </div>
                </div>
              </section>
            );
          })}

          {usages.length === 0 && (
            <p className="accounts-empty muted">등록된 계정이 없어요.</p>
          )}
        </div>

        {children}

        <div className="accounts-footer muted">
          <span>갱신 주기</span>
          <select
            className="btn accounts-interval"
            aria-label="갱신 주기"
            value={refreshSecs}
            onChange={(e) => void saveRefreshSecs(Number(e.target.value))}
          >
            <option value="30">30초</option>
            <option value="60">1분</option>
            <option value="300">5분</option>
          </select>
        </div>
      </div>
    </div>
  );
}

/** 마지막 갱신 시각(`tickAt`)부터 갱신 주기만큼의 카운트다운. 초마다 다시 그리는 범위를 이 컴포넌트 안으로 가둔다(App 전체가 아니라). */
function useTickSecs(tickAt: number): number {
  const [, force] = useState(0);
  const total = useRefreshSecs();
  useEffect(() => {
    const id = setInterval(() => force((n) => n + 1), 1000);
    return () => clearInterval(id);
  }, []);
  return Math.min(total, Math.max(0, total - Math.floor((Date.now() - tickAt) / 1000)));
}

export function LiveUsageCluster(props: { usages: AccountSummary[]; tickAt: number; onOpen: () => void }) {
  const { tickAt, ...rest } = props;
  return <UsageCluster {...rest} tickSecs={useTickSecs(tickAt)} />;
}

export function LiveAccountsPanel(props: Omit<Props, "tickSecs"> & { tickAt: number }) {
  const { tickAt, ...rest } = props;
  return <AccountsPanel {...rest} tickAt={tickAt} tickSecs={useTickSecs(tickAt)} />;
}
