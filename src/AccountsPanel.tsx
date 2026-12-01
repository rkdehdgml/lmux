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

/** 초기화까지 남은 시간. 이미 지났으면 빈 문자열. */
export function resetText(resetsAtSec: number, nowMs: number): string {
  const left = Math.floor(resetsAtSec - nowMs / 1000);
  if (left <= 0) return "";
  if (left < 60) return "곧 초기화";
  const minutes = Math.floor(left / 60);
  if (minutes < 60) return `${minutes}분 후 초기화`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours}시간 ${minutes % 60}분 후 초기화`;
  return `${Math.floor(hours / 24)}일 ${hours % 24}시간 후 초기화`;
}

/** 초기화 절대 시각. "오전 3:30에 초기화" 형식. */
export function resetAtText(resetsAtSec: number): string {
  if (resetsAtSec <= 0) return "";
  const d = new Date(resetsAtSec * 1000);
  const h = d.getHours();
  const ampm = h < 12 ? "오전" : "오후";
  const h12 = h === 0 ? 12 : h > 12 ? h - 12 : h;
  return `${ampm} ${h12}:${String(d.getMinutes()).padStart(2, "0")}에 초기화`;
}

/** 값을 받은 지 얼마나 됐는지. */
export function ageText(updatedMs: number, nowMs: number): string {
  const minutes = Math.floor((nowMs - updatedMs) / 60_000);
  if (minutes < 1) return "방금";
  if (minutes < 60) return `${minutes}분 전 기준`;
  return `${Math.floor(minutes / 60)}시간 전 기준`;
}

type Props = {
  usages: AccountSummary[];
  tickSecs: number;
  onClose: () => void;
  onRefresh: () => void;
};

export default function AccountsPanel({ usages, tickSecs, onClose, onRefresh }: Props) {
  const now = new Date();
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
          <button className="btn" onClick={onRefresh} aria-label="지금 갱신">
            <svg className="icon" viewBox="0 0 24 24" aria-hidden="true">
              <path d="M20 11a8 8 0 1 0-2.3 5.7" />
              <path d="M20 4v7h-7" />
            </svg>
            지금 갱신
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
            const avatarChar = acc.name.charAt(0);

            return (
              <section className="acc-card" key={acc.name}>
                <div className="acc-card-top">
                  <div className="acc-avatar">{avatarChar}</div>
                  <div className="acc-name-block">
                    <h2 className="acc-name">{acc.name}</h2>
                    <div className="acc-sub muted">
                      {acc.kind === "codex" ? "Codex" : "Claude Code"}
                      {acc.kind !== "codex" && rates ? ` · ${ageText(rates.updatedMs, Date.now())}` : ""}
                    </div>
                  </div>
                </div>

                {acc.paths.length > 0 && (
                  <div className="acc-paths mono muted">{acc.paths.join("\n")}</div>
                )}

                {!rates && (
                  <p className="acc-hint muted">
                    한도 정보 없음 — 이 계정으로 Lmux에서 Claude 세션을 열고 응답을 받으면 Claude가 알려 주는 사용률이 여기 보여요.
                  </p>
                )}

                {windows.map(([label, window, tokens]) => {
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
                          <span style={{ width: `${bar.width}%`, background: "#5B9DFF" }} />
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

        <div className="accounts-footer muted">
          <span>갱신 주기</span>
          <select className="btn accounts-interval" aria-label="갱신 주기" defaultValue="30">
            <option value="30">30초</option>
            <option value="60">1분</option>
            <option value="300">5분</option>
          </select>
        </div>
      </div>
    </div>
  );
}
