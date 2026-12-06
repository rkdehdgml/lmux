import { useCallback, useEffect, useState } from "react";
import { api, type SkillInfo } from "./api";
import { Dialog } from "./Dialog";
import { scopeLabel } from "./ClaudeSwitch";

const STATE_TEXT = { missing: "설치 안 됨", same: "설치됨", different: "내용이 달라요" } as const;

/** 설정 > 스킬: Windows·WSL 각각에 `lmux-cli` 스킬을 설치·제거한다. */
export default function SetSkills() {
  const [infos, setInfos] = useState<SkillInfo[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const [overwrite, setOverwrite] = useState<SkillInfo | null>(null);

  const load = useCallback(() => {
    api.skillStatus().then(setInfos, (e) => setError(String(e)));
  }, []);
  useEffect(load, [load]);

  const run = async (job: () => Promise<void>) => {
    setBusy(true);
    setError(undefined);
    try {
      await job();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
      load();
    }
  };

  return (
    <div className="set-skills">
      <h3>스킬</h3>
      <section className="skill-card" aria-label="lmux-cli 안내">
        <h4>
          lmux-cli <span className="muted">· Claude용 스킬</span>
        </h4>
        <p>Claude가 Lmux 안의 다른 에이전트(Codex 등)에게 일을 맡기고 결과를 받아 오게 해 주는 스킬이에요.</p>
        <p className="skill-label">할 수 있는 일</p>
        <ul>
          <li>같은 묶음에 있는 Codex를 찾아 지시를 보내요.</li>
          <li>Codex의 화면을 읽고, 끝날 때까지 기다려요.</li>
          <li>필요하면 숨김 세션으로 Codex를 새로 띄워요.</li>
        </ul>
        <p className="skill-label">알아 두세요</p>
        <ul>
          <li>설치되는 것은 파일 하나(<code>skills/lmux-cli/SKILL.md</code>)뿐이에요. 다른 설정은 건드리지 않아요.</li>
          <li>지시는 확인 없이 바로 전달돼요. 대상이 작업 중이거나 승인을 기다리면 안전하게 보내지 않아요.</li>
          <li>Windows와 WSL은 Claude 설정 폴더가 따로라서 각각 설치해야 해요.</li>
        </ul>
      </section>

      {error && <div className="dialog-error" role="alert">{error}</div>}
      {infos && infos.length === 0 && <p className="muted">Claude 설정 폴더를 찾지 못했어요. Claude를 한 번 실행한 뒤 다시 확인해 주세요.</p>}
      {infos?.map((info) => (
        <div className="skill-row" key={info.scope}>
          <div className="skill-row-main">
            <strong>{scopeLabel(info.scope)}</strong>
            <span className={`skill-state ${info.state ?? "unknown"}`}>
              {info.state ? STATE_TEXT[info.state] : "확인 못 함"}
            </span>
            <code className="muted skill-path">{info.path}</code>
            {info.error && <span className="muted">{info.error}</span>}
          </div>
          <div className="skill-row-actions">
            {info.state === "missing" && (
              <button className="btn primary" disabled={busy} onClick={() => run(() => api.skillInstall(info.scope))}>
                설치
              </button>
            )}
            {info.state === "different" && (
              <button className="btn" disabled={busy} onClick={() => setOverwrite(info)}>
                덮어쓰기…
              </button>
            )}
            {info.state === "same" && (
              <button className="btn" disabled={busy} onClick={() => run(() => api.skillUninstall(info.scope))}>
                제거
              </button>
            )}
          </div>
        </div>
      ))}

      {overwrite && (
        <Dialog
          title="같은 이름의 스킬이 이미 있어요"
          description={`${scopeLabel(overwrite.scope)}에 내용이 다른 lmux-cli 스킬이 있어요. 덮어쓸까요?`}
          submit="덮어쓰기"
          danger
          onClose={() => setOverwrite(null)}
          onSubmit={async () => {
            await api.skillInstall(overwrite.scope, true);
            setOverwrite(null);
            load();
          }}
        >
          <ul>
            <li>직접 고친 내용이 있다면 바뀌어요.</li>
            <li>기존 파일은 같은 폴더에 <code>SKILL.md.bak</code>으로 남겨 둬요.</li>
            <li>취소하면 아무것도 바꾸지 않아요.</li>
          </ul>
        </Dialog>
      )}
    </div>
  );
}
