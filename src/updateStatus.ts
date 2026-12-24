import type { UpdateStatus } from "./api";
import { josa } from "./josa";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;

function ago(ms: number): string {
  if (ms < MINUTE) return "방금";
  if (ms < HOUR) return `${Math.floor(ms / MINUTE)}분 전`;
  return `${Math.floor(ms / HOUR)}시간 전`;
}

/** 지금 상태를 한 줄로 적는다. */
export function describeUpdate(s: UpdateStatus): string {
  switch (s.type) {
    case "unsupported":
      return "설치 파일로 설치한 Lmux에서만 업데이트할 수 있어요.";
    case "idle":
      return "";
    case "checking":
      return "새 버전이 있는지 확인하고 있어요";
    case "latest":
      return `✓ 최신 버전이에요 · ${ago(Date.now() - s.checkedAt)} 확인`;
    case "available":
      return `새 버전 v${s.version}${josa(s.version, "이", "가")} 있어요.`;
    case "downloading":
      return `v${s.version}${josa(s.version, "을", "를")} 내려받고 있어요${s.percent === null ? "" : ` · ${s.percent}%`}`;
    case "ready": {
      const it = `v${s.version}${josa(s.version, "을", "를")}`;
      if (s.waiting) return `일하는 에이전트가 끝나면 ${it} 설치해요.`;
      return s.failed ? `${it} 설치하지 못했어요. 다시 설치해 주세요.` : `${it} 내려받았어요. 다음에 켤 때 설치돼요.`;
    }
  }
}

/** 켠 뒤 첫 확인이 어디까지 갔는지. `ask`는 새 버전이 있어 물어볼 때, `done`은 물어볼 것이 없을 때. */
export type StartPhase = "before" | "checking" | "ask" | "done";

export function nextStartPhase(phase: StartPhase, status: UpdateStatus): StartPhase {
  if (phase === "ask" || phase === "done") return phase;
  if (status.type === "checking" || status.type === "downloading") return "checking";
  // 지난번에 설치하지 못한 것은 더 새 버전이 있는지 확인한 뒤에 묻는다.
  if (status.type === "ready" && (phase === "checking" || !status.failed)) return "ask";
  return phase === "before" && (status.type === "idle" || status.type === "ready") ? "before" : "done";
}
