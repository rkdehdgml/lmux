import { useEffect, useState } from "react";
import { api, type SkillInfo } from "./api";
import { Dialog } from "./Dialog";
import { scopeLabel } from "./ClaudeSwitch";

/** 설치 뒤 첫 실행에서 `lmux-cli` 스킬을 설치할지 묻는다(Windows·WSL 각각 선택). 답하면 다시 묻지 않는다. */
export default function SkillPrompt({ onOpenSettings }: { onOpenSettings: () => void }) {
  const [infos, setInfos] = useState<SkillInfo[] | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [open, setOpen] = useState(false);

  useEffect(() => {
    let alive = true;
    api
      .skillPromptPending()
      .then(async (pending) => {
        if (!pending || !alive) return;
        const list = await api.skillStatus();
        if (!alive) return;
        setInfos(list);
        setPicked(new Set(list.filter((i) => i.state === "missing").map((i) => i.scope)));
        setOpen(true);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, []);

  if (!open || !infos) return null;
  const close = () => {
    setOpen(false);
    void api.skillPromptDone().catch(() => {});
  };
  return (
    <Dialog
      title="lmux-cli 스킬을 설치할까요?"
      description="Claude가 Lmux 안의 Codex 같은 다른 에이전트에게 일을 맡길 수 있게 해 주는 스킬이에요. 설치할 위치를 골라 주세요."
      submit="선택한 곳에 설치"
      onClose={close}
      onSubmit={async () => {
        for (const scope of picked) await api.skillInstall(scope);
        close();
      }}
    >
      <ul className="skill-prompt-list">
        {infos.map((i) => (
          <li key={i.scope}>
            <label>
              <input
                type="checkbox"
                disabled={i.state !== "missing"}
                checked={picked.has(i.scope)}
                onChange={(e) => {
                  const next = new Set(picked);
                  if (e.target.checked) next.add(i.scope);
                  else next.delete(i.scope);
                  setPicked(next);
                }}
              />{" "}
              <strong>{scopeLabel(i.scope)}</strong>{" "}
              <span className="muted">
                {i.state === "same" && "이미 설치돼 있어요"}
                {i.state === "different" && "같은 이름의 다른 스킬이 있어요 — 설정 > 스킬에서 확인해 주세요"}
                {i.state === null && "상태를 읽지 못했어요"}
              </span>
            </label>
          </li>
        ))}
      </ul>
      <p className="muted">
        파일 하나(<code>skills/lmux-cli/SKILL.md</code>)만 설치돼요. 나중에{" "}
        <button type="button" className="link-btn" onClick={() => { close(); onOpenSettings(); }}>
          설정 &gt; 스킬
        </button>
        에서도 설치·제거할 수 있어요.
      </p>
    </Dialog>
  );
}
