import { type FormEvent, type KeyboardEvent, useEffect, useMemo, useRef, useState } from "react";
import { api, type AgentOptions, type Project } from "../api";
import { Dialog } from "../Dialog";
import { ModelSelect, SkillPicker } from "../WorkflowPickers";
import { type Bot, type BotAgent, chatApi } from "./api";
import { Avatar } from "./Avatar";
import { AGENT_LABEL, COLORS, folderName, MAX_NAME, MAX_RULES, MAX_SKILLS, nameProblem, permissionBlocked, permissionDetail, PERMISSIONS } from "./rules";
import type { Chat } from "./useChat";
import { useFirstFocus } from "./useFirstFocus";
import { useHeldFocus } from "../useHeldFocus";

type Props = {
  chat: Chat;
  /** 없으면 새 봇. */
  bot?: Bot;
  projects: Project[];
};

const AGENTS: BotAgent[] = ["claude", "codex"];
/** 봇은 Windows에서 돌므로 드라이브 문자가 있는 폴더만 고를 수 있다. */
const usable = (path: string): boolean => /^[A-Za-z]:[\\/]/.test(path);
const same = (a: Bot, b: Bot): boolean => JSON.stringify(a) === JSON.stringify(b);

function blank(bots: Bot[], projects: Project[]): Bot {
  const folder = projects.find((p) => usable(p.path))?.path ?? "";
  return { id: "", name: "", color: bots.length % COLORS.length, agent: "claude", model: "", skills: [], rules: "", folder, permission: folder ? "ask" : "read" };
}

/** 복제한 봇의 이름: 12자를 넘지 않게 뒤에 번호를 붙인다. */
function copyName(name: string, bots: Bot[]): string {
  for (let n = 2; ; n++) {
    const tail = String(n);
    const next = [...name].slice(0, MAX_NAME - tail.length).join("") + tail;
    if (!bots.some((b) => b.name.toLowerCase() === next.toLowerCase())) return next;
  }
}

/** 스킬 검색 같은 칸에서 Enter를 눌러 봇이 저장되지 않게 한다. 이름 칸과 단추에서는 된다. */
function onlyNameSubmits(e: KeyboardEvent) {
  if (e.key === "Enter" && e.target instanceof HTMLInputElement && e.target.id !== "bot-name") e.preventDefault();
}

/** 이 PC의 에이전트와 모델·스킬 목록. 못 읽어도 봇은 만들 수 있다. */
function useAgents() {
  const [options, setOptions] = useState<AgentOptions>();
  const [installed, setInstalled] = useState<Record<BotAgent, boolean>>();
  const [unknown, setUnknown] = useState(false);
  const [noOptions, setNoOptions] = useState(false);
  useEffect(() => {
    let alive = true;
    api.agentOptions("Windows").then((o) => alive && setOptions(o), () => alive && setNoOptions(true));
    chatApi.agents().then((l) => alive && Array.isArray(l) && setInstalled({ claude: false, codex: false, ...Object.fromEntries(l.map((a) => [a.agent, a.installed])) }), () => alive && setUnknown(true));
    return () => {
      alive = false;
    };
  }, []);
  return { options, installed, unknown, noOptions };
}

/** 봇 만들기·고치기. 저장하지 않고 옮기면 먼저 묻는다(`chat.dirty`). */
export function BotForm({ chat, bot, projects }: Props) {
  // 저장하고 나면 부모가 새 `key`로 다시 만들어 저장된 값에서 시작한다.
  const [start] = useState(() => bot ?? blank(chat.bots, projects));
  const [draft, setDraft] = useState(start);
  const [problem, setProblem] = useState<string>();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const { options, installed, unknown, noOptions } = useAgents();
  const isNew = !draft.id;
  const nameBox = useRef<HTMLInputElement>(null);
  useFirstFocus(nameBox, isNew);
  const formBox = useRef<HTMLFormElement>(null);
  const holdFocus = useHeldFocus(formBox, error);
  const done = chat.view.at === "bot" && !chat.dirty ? chat.view.done : undefined;
  const others = useMemo(() => chat.bots.filter((b) => b.id !== draft.id), [chat.bots, draft.id]);

  const update = (change: Partial<Bot>) => {
    const next = { ...draft, ...change };
    // 새로 고른 에이전트·폴더로는 쓸 수 없는 권한이면 가장 좁은 권한으로 내린다.
    const allowed = permissionBlocked(next.permission, next) ? { ...next, permission: "read" as const } : next;
    setDraft(allowed);
    chat.setDirty(!same(allowed, start));
    setError(undefined);
  };
  const changeAgent = (agent: BotAgent) => {
    if (agent !== draft.agent) update({ agent, model: "", skills: [] });
  };

  const save = async (e: FormEvent) => {
    e.preventDefault();
    const bad = nameProblem(draft.name, others);
    setProblem(bad);
    if (bad) return nameBox.current?.focus();
    holdFocus();
    setBusy(true);
    setError(undefined);
    try {
      const saved = await chatApi.saveBot(draft);
      await chat.refresh();
      chat.go({ at: "bot", id: saved.id, done: isNew ? "봇을 만들었어요" : "저장했어요" }, true);
    } catch (e2) {
      setError(String(e2));
    } finally {
      setBusy(false);
    }
  };
  const duplicate = async () => {
    holdFocus();
    setBusy(true);
    setError(undefined);
    try {
      const saved = await chatApi.saveBot({ ...draft, id: "", name: copyName(draft.name.trim() || start.name, chat.bots) });
      await chat.refresh();
      chat.go({ at: "bot", id: saved.id, done: "복제했어요" });
    } catch (e2) {
      setError(String(e2));
    } finally {
      setBusy(false);
    }
  };

  const folders = [...new Map(projects.filter((p) => usable(p.path)).map((p) => [p.path, p.name])).entries()];
  const known = !draft.folder || folders.some(([path]) => path === draft.folder);
  return (
    <div className="chat-page">
      <form ref={formBox} className="chat-form" noValidate inert={busy} onKeyDown={onlyNameSubmits} onSubmit={(e) => void save(e)}>
        <div className="wide chat-form-head">
          <Avatar name={draft.name.trim() || "봇"} color={draft.color} />
          <h1>{isNew ? "새 봇 만들기" : start.name}</h1>
          <span className="chat-done" role="status">{done}</span>
          {!isNew && <button type="button" className="btn" onClick={() => void chat.openDirect(draft.id)}>1:1 대화</button>}
        </div>
        <div className="field">
          <label htmlFor="bot-name">이름</label>
          <input ref={nameBox} id="bot-name" className="input" value={draft.name} maxLength={MAX_NAME} placeholder="예: 검토관" autoComplete="off" aria-invalid={!!problem} aria-describedby="bot-name-hint bot-name-bad" onChange={(e) => { update({ name: e.target.value }); setProblem(undefined); }} />
          <span id="bot-name-hint" className="hint dim">대화에서 @이름으로 불러요. 띄어쓰기 없이 {MAX_NAME}자까지.</span>
          <span id="bot-name-bad" className="chat-bad" role="alert">{problem}</span>
        </div>
        <div className="field" role="group" aria-labelledby="bot-color">
          <span id="bot-color" className="chat-legend">색</span>
          <div className="chat-colors">
            {COLORS.map((c, i) => <button key={c} type="button" style={{ background: c }} aria-label={`색 ${i + 1}`} aria-pressed={draft.color === i} onClick={() => update({ color: i })} />)}
          </div>
        </div>
        <fieldset className="field wide">
          <legend>에이전트</legend>
          <div className="chat-cards two">
            {AGENTS.map((a) => {
              const missing = installed && !installed[a];
              return (
                <label key={a} className="chat-card">
                  <input type="radio" name="bot-agent" checked={draft.agent === a} disabled={missing && draft.agent !== a} onChange={() => changeAgent(a)} />
                  <span><b>{AGENT_LABEL[a]}</b><small className={missing ? "chat-wait" : undefined}>{unknown ? "설치되어 있는지 확인하지 못했어요" : !installed ? "확인하는 중이에요" : missing ? "이 PC에서 찾지 못했어요" : "이 PC에 설치되어 있어요"}</small></span>
                </label>
              );
            })}
          </div>
        </fieldset>
        <div className="field">
          <label htmlFor="bot-model">모델</label>
          <ModelSelect key={draft.agent} id="bot-model" agent={draft.agent} value={draft.model} models={options?.[draft.agent].models ?? []} onChange={(model) => update({ model })} />
        </div>
        <div className="field">
          <label htmlFor="bot-folder">작업 폴더</label>
          <select id="bot-folder" className="input" value={draft.folder} onChange={(e) => update({ folder: e.target.value })}>
            {folders.map(([path, name]) => <option key={path} value={path}>{name} · {path}</option>)}
            {!known && <option value={draft.folder}>{folderName(draft.folder)} · {draft.folder}</option>}
            <option value="">폴더 없음(대화만)</option>
          </select>
          <span className="hint dim">작업 화면에 추가한 프로젝트에서 골라요. WSL 폴더는 봇이 쓸 수 없어요.</span>
        </div>
        <div className="field wide">
          <label htmlFor="bot-rules">지침</label>
          <textarea id="bot-rules" className="input" value={draft.rules} maxLength={MAX_RULES} placeholder="이 봇의 역할, 말투, 하지 말 것을 적어 주세요." onChange={(e) => update({ rules: e.target.value })} />
          <span className="hint dim">{draft.rules.length} / {MAX_RULES}자. 지침에 @다른봇을 적으면 일을 넘기게 할 수 있어요.</span>
        </div>
        <div className="field wide" role="group" aria-labelledby="bot-skills">
          <span id="bot-skills" className="chat-legend">스킬</span>
          {noOptions && <span className="chat-bad" role="alert">모델과 스킬 목록을 읽지 못했어요. 봇 설정을 닫았다가 다시 열어 주세요.</span>}
          <SkillPicker key={draft.agent} value={draft.skills} skills={options?.[draft.agent].skills ?? []} onChange={(skills) => (skills.length > MAX_SKILLS ? setError(`스킬은 ${MAX_SKILLS}개까지 고를 수 있어요`) : update({ skills }))} />
        </div>
        <fieldset className="field wide">
          <legend>권한</legend>
          <div className="chat-cards">
            {PERMISSIONS.map((p) => {
              const blocked = permissionBlocked(p.id, draft);
              return (
                <label key={p.id} className="chat-card">
                  <input type="radio" name="bot-permission" checked={draft.permission === p.id} disabled={!!blocked} onChange={() => update({ permission: p.id })} />
                  <span><b>{p.label}</b><small className={blocked ? "chat-wait" : undefined}>{blocked ?? permissionDetail(p.id, draft.agent)}</small></span>
                </label>
              );
            })}
          </div>
        </fieldset>
        {error && <div className="wide chat-bad" role="alert">{error}</div>}
        <div className="wide chat-form-foot">
          <button type="submit" className="btn primary" disabled={busy || (!isNew && !chat.dirty)}>{isNew ? "봇 만들기" : "저장"}</button>
          <button type="button" className="btn" onClick={() => chat.go({ at: "room" })}>{isNew || chat.dirty ? "취소" : "닫기"}</button>
          {!isNew && (
            <>
              <span className="grow" />
              <button type="button" className="btn" disabled={busy || chat.dirty} title={chat.dirty ? "먼저 저장해 주세요" : undefined} onClick={() => void duplicate()}>복제</button>
              <button type="button" className="btn danger" disabled={busy} onClick={() => setDeleting(true)}>삭제</button>
            </>
          )}
        </div>
      </form>
      {deleting && (
        <Dialog title="봇 삭제" description={`"${start.name}" 봇을 지우고 모든 단톡방에서 빼요. 지난 대화는 남아요.`} submit="삭제" danger onClose={() => setDeleting(false)} onSubmit={async () => {
          await chatApi.deleteBot(start.id);
          await chat.refresh();
          chat.go({ at: "room" }, true);
        }} />
      )}
    </div>
  );
}
