import { useState } from "react";
import { api } from "./api";
import { describeUpdate } from "./updateStatus";
import { useUpdate } from "./useUpdate";

/** 정보 화면 머리의 업데이트 상태와 단추. `auto`가 꺼져 있으면 찾기만 하고 내려받을지는 따로 묻는다. */
export function UpdateHead({ auto }: { auto: boolean }) {
  const { status } = useUpdate();
  const [error, setError] = useState<string>();
  const [asking, setAsking] = useState(false);
  const run = async (action: () => Promise<void>) => {
    setError(undefined);
    setAsking(false);
    try {
      await action();
    } catch (e) {
      setError(String(e));
    }
  };
  const text = describeUpdate(status);
  const ready = status.type === "ready" ? status : undefined;
  const busy = status.type === "checking" || status.type === "downloading" || status.type === "unsupported";
  return (
    <div className="update-head">
      <div role="status" className={`update-text${status.type === "latest" ? " ok" : ""}`}>
        {text}
      </div>
      {error && <div role="alert" className="about-fail">{error}</div>}
      {ready && asking ? (
        <div role="group" aria-label="지금 설치할까요?" className="update-ask">
          <span>Lmux가 꺼졌다가 새 버전으로 다시 켜져요. 실행 중인 세션과 명령은 모두 멈춰요.</span>
          <button type="button" className="btn" autoFocus onClick={() => setAsking(false)}>
            취소
          </button>
          <button type="button" className="btn primary" onClick={() => void run(api.updateInstall)}>
            껐다 켜서 설치
          </button>
        </div>
      ) : (
        <div className="update-actions">
          {(!ready || ready.failed) && (
            <button type="button" className="btn" disabled={busy || ready?.waiting} onClick={() => void run(() => api.updateCheck(auto))}>
              업데이트 확인
            </button>
          )}
          {status.type === "available" && (
            <button type="button" className="btn primary" onClick={() => void run(() => api.updateCheck(true))}>
              내려받기
            </button>
          )}
          {ready &&
            (ready.waiting ? (
              <button type="button" className="btn" onClick={() => void run(api.updateCancel)}>
                설치 취소
              </button>
            ) : (
              <button type="button" className="btn primary" onClick={() => setAsking(true)}>
                {ready.failed ? "다시 설치" : "지금 설치"}
              </button>
            ))}
        </div>
      )}
    </div>
  );
}
