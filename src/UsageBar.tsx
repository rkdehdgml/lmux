import { accountTitle, rateBar, resetAtText, resetLeft } from "./AccountsPanel";
import type { AccountSummary, RateWindow } from "./api";

const ENVS = [
  { id: "windows", label: "Windows" },
  { id: "wsl", label: "WSL" },
] as const;

const windows = (acc: AccountSummary): [string, RateWindow][] =>
  ([["5h", acc.rateLimits?.fiveHour], ["7d", acc.rateLimits?.sevenDay]] as const).flatMap(([label, w]) =>
    w && rateBar(w) ? [[label, w] as [string, RateWindow]] : [],
  );

/** 막대 색을 바꾸는 사용률(%). 한도가 가까워졌다는 표시다. */
const HIGH = 80;
/** 이 수를 넘으면 좁은 창에서 막대와 이름을 먼저 줄인다. */
const MANY = 3;

/** 이메일·초기화 시각은 빼고 설명 글로 보인다. */
function tip(acc: AccountSummary, now: number): string {
  const lines = windows(acc).map(([label, w]) => {
    const left = resetLeft(w.resetsAt, now);
    return `${label} ${rateBar(w)!.text}${left ? ` · ${left} 남음 · ${resetAtText(w.resetsAt, now)}` : ""}`;
  });
  return [`${accountTitle(acc)}${acc.email ? ` · ${acc.email}` : ""}`, ...(lines.length ? lines : ["이 계정으로 세션이 응답하면 한도가 보여요"])].join("\n");
}

/** 상태 줄의 사용량: Windows와 WSL을 따로 묶는다. 같은 계정을 양쪽에서 쓰면 한도도 하나라 같은 값이 나온다. 좁으면 막대부터 숨기고, 더 좁으면 환경마다 5시간 최댓값만 보인다. */
export function UsageBar({ usages, onOpen }: { usages: AccountSummary[]; onOpen: () => void }) {
  const now = Date.now();
  const envs = ENVS.map((e) => ({ ...e, list: usages.filter((u) => u.platforms.includes(e.id)) })).filter((e) => e.list.length > 0);
  if (envs.length === 0) return null;
  return (
    <button type="button" className={`use${envs.reduce((n, e) => n + e.list.length, 0) > MANY ? " many" : ""}`} aria-label="계정 사용량 패널 열기" onClick={onOpen}>
      {envs.map((e) => {
        const five = e.list.flatMap((a) => windows(a).filter(([l]) => l === "5h").map(([, w]) => w.usedPercentage));
        return (
          <span className="use-env" key={e.id}>
            <span className="use-tag">{e.label}</span>
            {e.list.map((acc) => {
              const wins = windows(acc);
              return (
                <span className="use-acc" key={acc.name} title={tip(acc, now)}>
                  {accountTitle(acc)}
                  {wins.length === 0 && <b>—</b>}
                  {wins.map(([label, w]) => (
                    <span className="use-win" key={label}>
                      {label}
                      <span className="use-bar" aria-hidden="true">
                        <i className={w.usedPercentage >= HIGH ? "high" : ""} style={{ width: `${rateBar(w)!.width}%` }} />
                      </span>
                      <b>{rateBar(w)!.text}</b>
                    </span>
                  ))}
                </span>
              );
            })}
            <span className="use-min" title={e.list.map((a) => tip(a, now)).join("\n\n")}>
              5h <b>{five.length ? `${Math.round(Math.max(...five))}%` : "—"}</b>
            </span>
          </span>
        );
      })}
    </button>
  );
}
