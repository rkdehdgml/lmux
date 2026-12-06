import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, type ClaudeSwitchInfo } from "./api";

export const scopeLabel = (scope: string) => (scope.startsWith("wsl:") ? `WSL · ${scope.slice(4)}` : "Windows");

/** Claude 계정 전환. 예약하면 모든 대화가 끝난 때 자동으로 바뀌고 같은 대화로 다시 열린다. */
export default function ClaudeSwitch({ onNotice }: { onNotice: (message: string) => void }) {
  const [infos, setInfos] = useState<ClaudeSwitchInfo[]>([]);
  const [asking, setAsking] = useState<{ scope: string; email: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const [nowScope, setNowScope] = useState<string | null>(null); // "지금 바로 전환"을 누른 뒤 응답이 올 때까지

  // 늦게 도착한 옛 응답이 최신 화면을 덮지 않게 마지막 요청의 응답만 반영한다.
  const seq = useRef(0);
  const load = useCallback(() => {
    const mine = ++seq.current;
    api.claudeSwitchList().then(
      (list) => mine === seq.current && setInfos(list),
      (e) => onNotice(String(e)),
    );
  }, [onNotice]);

  useEffect(() => {
    load();
    const off = listen<void>("claude-switch-changed", load);
    return () => void off.then((f) => f());
  }, [load]);

  // 대기·전환 중에는 2초마다 새로 읽어 남은 대화 수와 진행 상태를 맞춘다.
  const active = infos.some((i) => i.pending || i.switching);
  useEffect(() => {
    if (!active) return;
    const t = setInterval(load, 2000);
    return () => clearInterval(t);
  }, [active, load]);

  const run = async (job: () => Promise<unknown>, done?: string | ((r: unknown) => string)) => {
    setBusy(true);
    try {
      const r = await job();
      if (done) onNotice(typeof done === "function" ? done(r) : done);
    } catch (e) {
      onNotice(String(e));
    } finally {
      setBusy(false);
      load();
    }
  };

  // 로그아웃해 현재 계정이 없어도 보관·예약이 있으면 보여 준다(예약 취소·복구를 할 수 있게).
  const shown = infos.filter((i) => i.current || i.saved.length > 0 || i.pending);
  if (shown.length === 0) return null;
  return (
    <section className="acc-switch" aria-label="Claude 계정 전환">
      <h2 className="acc-switch-title">Claude 계정 전환</h2>
      {shown.map((info) => {
          const others = info.saved.filter((e) => e !== info.current?.toLowerCase());
          const registered = !!info.current && others.length < info.saved.length;
          return (
            <div className="acc-switch-row" key={info.scope}>
              <div className="acc-switch-head">
                <span className="usage-platform">{scopeLabel(info.scope)}</span>
                <span className="mono">{info.current ?? "로그아웃됨"}</span>
                <span className="muted">· Claude 세션 {info.sessions}개</span>
              </div>
              {info.switching || nowScope === info.scope ? (
                <div className="acc-switch-progress" role="status">
                  <span>
                    <strong>계정 전환 중…</strong> Claude를 닫고 계정을 바꾼 뒤 같은 대화로 다시 열어요. 끝날 때까지 기다려 주세요.
                  </span>
                  <div className="acc-switch-bar" role="progressbar" aria-busy="true" aria-label="계정 전환 중">
                    <i />
                  </div>
                </div>
              ) : info.pending ? (
                <div className="acc-switch-pending">
                  <span>
                    <strong>{info.pending}</strong> 전환 대기 중 —{" "}
                    {info.waiting > 0 ? `아직 끝나지 않은 대화 ${info.waiting}개를 기다려요. ` : "곧 전환해요. "}
                    다 끝나면 자동으로 바뀌어요. 지켜보지 않아도 되지만 Lmux를 닫으면 예약이 사라져요.
                  </span>
                  <div className="acc-switch-bar slim" role="progressbar" aria-busy="true" aria-label="전환 대기 중">
                    <i />
                  </div>
                  <button className="btn" disabled={busy} onClick={() => run(() => api.claudeSwitchCancel(info.scope))}>
                    예약 취소
                  </button>
                </div>
              ) : (
                <div className="acc-switch-actions">
                  {others.map((email) => (
                    <button className="btn" key={email} disabled={busy} onClick={() => setAsking({ scope: info.scope, email })}>
                      {email}(으)로 전환
                    </button>
                  ))}
                  {registered ? (
                    <span className="muted">현재 계정 등록됨</span>
                  ) : (
                  <button
                    className="btn"
                    disabled={busy}
                    onClick={() => run(() => api.claudeSwitchRegister(info.scope), (r) => `${r} 계정을 ${info.scope === "default" ? "Windows" : "WSL"}에 등록했어요`)}
                  >
                    현재 계정 등록
                  </button>
                  )}
                </div>
              )}
              {!info.pending && !info.switching && others.length === 0 && (
                <p className="acc-hint muted">
                  다른 계정으로 바꾸려면 ① 이 세션에서 <code>/login</code>으로 바꿀 계정에 로그인 → ② 여기서 “현재 계정 등록” →
                  ③ 원래 계정으로 다시 로그인해 “현재 계정 등록” 순서로 한 번만 등록해 두세요. 등록한 로그인 정보는 이 PC에만 저장돼요.
                </p>
              )}
            </div>
          );
        })}
      {asking && (
        <div className="acc-switch-confirm" role="alertdialog" aria-label="계정 전환 안내">
          <strong>{asking.email} 계정으로 전환할까요?</strong>
          <ul>
            <li>지금 진행 중인 대화가 모두 끝나면 자동으로 전환돼요. 기다리며 지켜보지 않아도 되지만, Lmux를 닫으면 예약은 사라져요.</li>
            <li>전환되면 Claude가 같은 대화(<code>--resume</code>)로 다시 열려요. 세션은 그대로 유지돼요.</li>
            <li>"지금 바로 전환"은 기다리지 않아요. 숨김 세션을 포함해 이 위치의 Claude가 모두 닫혔다가 다시 열리고, 작업 중인 응답은 끊겨요.</li>
            <li>백그라운드 작업은 다시 열릴 때 종료돼요.</li>
            <li>같은 로그인을 쓰는 이 위치(Windows 또는 WSL)의 모든 Claude 세션에 적용돼요.</li>
            <li>직접 터미널에서 띄운 Claude는 감지하지 못해요.</li>
            <li>등록한 지 오래됐거나 다른 곳에서 로그아웃하면 전환 뒤 다시 로그인해야 할 수 있어요.</li>
          </ul>
          <div className="acc-switch-actions">
            <button
              className="btn primary"
              disabled={busy}
              onClick={() => {
                const { scope, email } = asking;
                setAsking(null);
                void run(() => api.claudeSwitchRequest(scope, email));
              }}
            >
              전환 예약
            </button>
            <button
              className="btn"
              disabled={busy}
              title="기다리지 않고 지금 모든 Claude(숨김 포함)를 닫았다가 같은 대화로 다시 열어요. 작업 중인 응답은 끊겨요."
              onClick={() => {
                const { scope, email } = asking;
                setAsking(null);
                setNowScope(scope);
                void run(() => api.claudeSwitchRequest(scope, email, true)).finally(() => setNowScope(null));
              }}
            >
              지금 바로 전환
            </button>
            <button className="btn" onClick={() => setAsking(null)}>
              취소
            </button>
          </div>
        </div>
      )}
    </section>
  );
}
