import { useEffect, useMemo, useState } from "react";
import { api, type Project, type Workflow, type WorkflowRun } from "../api";
import { ENV_LABEL, nextStep, workflowTurns } from "../workflow";
import type { Flow, Room } from "./api";
import { fillOwners, newFlow, runOf, stepLook } from "./flow";
import { conversationText, membersOf } from "./rules";
import type { Chat } from "./useChat";

/** 첫 지시로 넣을 수 있는 글자 수(백엔드 4000자에서 앞에 붙는 안내를 뺀 값). */
const MAX_REQUEST = 3800;

export type FlowStart = { room: Room; workflow: Workflow; owners: Record<string, string>; projectId: string; request: string };

type Props = {
  chat: Chat;
  room: Room;
  projects: Project[];
  runs: WorkflowRun[];
  /** 설정에서 워크플로를 껐으면 거짓. */
  enabled: boolean;
  onFlow: (change: (now: Flow | null) => Flow | null) => Promise<boolean>;
  onStart: (start: FlowStart) => Promise<void>;
};

function useWorkflows() {
  const [list, setList] = useState<Workflow[]>();
  const [error, setError] = useState<string>();
  useEffect(() => {
    let alive = true;
    api.workflowList().then((l) => alive && setList(Array.isArray(l) ? l : []), (e) => alive && setError(String(e)));
    return () => {
      alive = false;
    };
  }, []);
  return { list, error };
}

type StepsProps = { workflow: Workflow; run?: WorkflowRun; owners: Record<string, string>; members: { id: string; name: string }[]; locked: boolean; onOwner: (step: string, bot: string) => void };

function Steps({ workflow, run, owners, members, locked, onOwner }: StepsProps) {
  const waiting = new Set(run ? workflowTurns([run]).map((t) => t.nodeId) : []);
  return (
    <ol className="chat-steps">
      {workflow.nodes.map((n, i) => {
        const look = stepLook(run, n.id, waiting.has(n.id));
        return (
          <li key={n.id} className={look.state}>
            <i aria-hidden="true">{look.state === "done" ? "✓" : i + 1}</i>
            <span>{n.title}<small>{look.label}</small></span>
            {n.agent === "user" ? <span className="dim">나</span> : (
              <select className="input" aria-label={`${n.title} 담당`} value={owners[n.id] ?? ""} disabled={locked} onChange={(e) => onOwner(n.id, e.target.value)}>
                {members.map((b) => <option key={b.id} value={b.id}>{b.name}</option>)}
              </select>
            )}
          </li>
        );
      })}
    </ol>
  );
}

function StartBox({ chat, room, projects, workflow, owners, folder, onStart }: Pick<Props, "chat" | "room" | "projects" | "onStart"> & { workflow: Workflow; owners: Record<string, string>; folder: string }) {
  const own = chat.flowTextOf(room.id);
  const [projectId, setProjectId] = useState(() => (projects.find((p) => p.path === folder) ?? projects[0])?.id ?? "");
  const { busy, error } = chat.startOf(room.id);
  const request = own ? own.text.slice(0, MAX_REQUEST) : conversationText(chat.log.messages, MAX_REQUEST);
  if (!projects.length) return <p className="hint dim">작업 화면에서 프로젝트를 추가하면 시작할 수 있어요.</p>;
  return (
    <>
      <div className="field">
        <label htmlFor="flow-project">작업할 프로젝트</label>
        <select id="flow-project" className="input" value={projectId} onChange={(e) => setProjectId(e.target.value)}>
          {projects.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
        </select>
      </div>
      <div className="field">
        <label htmlFor="flow-text">첫 단계에 전할 내용</label>
        <textarea id="flow-text" className="input" maxLength={MAX_REQUEST} value={request} readOnly={busy} onChange={(e) => chat.setFlowText(room.id, { text: e.target.value, picked: !!own?.picked })} />
        <span className="hint dim">{own?.picked ? "고른 글이에요. 고쳐서 보낼 수 있어요." : "최근 대화를 모았어요. 고쳐서 보낼 수 있어요."}</span>
      </div>
      <button type="button" className="btn primary" disabled={busy || !request.trim()} onClick={() => void chat.startFlow(room.id, own, () => onStart({ room, workflow, owners, projectId, request: request.trim() }))}>{busy ? "시작하는 중" : "이 대화로 시작"}</button>
      <p className="hint dim">단계는 터미널 세션에서 진행돼요. 봇의 에이전트·모델·스킬·지침을 쓰고, 허락은 그 터미널에서 물어봐요. 실행 환경: {ENV_LABEL[workflow.env]}</p>
      {error && <p className="chat-bad" role="alert">{error}</p>}
    </>
  );
}

/** 방 설정의 "워크플로": 단계마다 담당 봇을 정하고, 대화 내용으로 시작하고, 진행을 이 방에서 본다. */
export function FlowTab({ chat, room, projects, runs, enabled, onFlow, onStart }: Props) {
  const { list, error } = useWorkflows();
  const [sending, setSending] = useState(false);
  const members = useMemo(() => membersOf(room, chat.bots), [room, chat.bots]);
  const flow = room.flow;
  const saved = flow && list?.find((w) => w.id === flow.workflowId);
  const run = runOf(room, runs);
  if (!enabled) return <p className="hint dim">설정에서 "워크플로 사용"을 켜면 이 방에 연결할 수 있어요.</p>;
  if (error) return <p className="chat-bad" role="alert">워크플로를 읽지 못했어요: {error}</p>;
  if (!list) return <p className="hint dim">워크플로를 읽는 중이에요.</p>;
  if (!list.length) return <p className="hint dim">워크플로가 없어요. 작업 화면의 워크플로에서 먼저 만들어 주세요.</p>;
  const next = run && nextStep(run);
  const sendable = run && next && next.session !== null && next.missing.length === 0;
  const finished = !!run && run.workflow.nodes.every((n) => run.nodeState[n.id] === "done");
  const active = !!run && !finished;
  // 끝난 진행은 같은 워크플로를 고른 동안에만 결과를 보인다. 다른 것을 고르면 새로 시작할 단계를 보인다.
  const workflow = active ? run.workflow : saved;
  const past = run && (active || run.workflow.id === saved?.id) ? run : undefined;
  const owners = workflow && flow ? fillOwners(workflow, flow.owners, members) : {};
  const picked = chat.flowTextOf(room.id)?.picked;
  return (
    <>
      {picked && (!flow || active) && <p className="chat-note" role="status">{flow ? "지금 워크플로가 끝나면" : "아래에서 워크플로를 연결하면"} 고른 글로 시작할 수 있어요.</p>}
      <label className="chat-card">
        <input type="checkbox" checked={!!flow} disabled={!members.length} onChange={(e) => { const next = e.target.checked ? newFlow(list[0], members) : null; void onFlow(() => next); }} />
        <span><b>워크플로 연결</b><small>대화 내용으로 워크플로를 시작하고 진행 상황을 이 방에서 봐요.</small></span>
      </label>
      {flow && (
        <>
          <div className="field">
            <label htmlFor="flow-pick">워크플로</label>
            <select id="flow-pick" className="input" value={saved?.id ?? ""} disabled={active} onChange={(e) => {
              const w = list.find((x) => x.id === e.target.value);
              if (w) void onFlow((now) => ({ ...(now ?? flow), workflowId: w.id, owners: fillOwners(w, {}, members) }));
            }}>
              {!saved && <option value="">지워진 워크플로예요. 다시 골라 주세요</option>}
              {list.map((w) => <option key={w.id} value={w.id}>{w.name}</option>)}
            </select>
          </div>
          {workflow && <Steps workflow={workflow} run={past} owners={owners} members={members} locked={active} onOwner={(step, bot) => void onFlow((now) => ({ ...(now ?? flow), owners: { ...fillOwners(workflow, now?.owners ?? {}, members), [step]: bot } }))} />}
          {sendable && (
            <button type="button" className="btn" disabled={sending} onClick={() => { setSending(true); void chat.act(api.wfSend(run.key, next.no, run.round)).finally(() => setSending(false)); }}>
              {next.no}단계 {run.nodeState[run.workflow.nodes[next.no - 1].id] === "run" ? "다시 보내기" : "보내기"}
            </button>
          )}
          {!active && saved && <StartBox key={saved.id} chat={chat} room={room} projects={projects} workflow={saved} owners={owners} folder={members[0]?.folder ?? ""} onStart={onStart} />}
          <label className="chat-card">
            <input type="checkbox" checked={flow.notify} onChange={(e) => { const notify = e.target.checked; void onFlow((now) => ({ ...(now ?? flow), notify })); }} />
            <span><b>단계가 바뀌면 알리기</b><small>시작과 완료를 이 방에 적어요.</small></span>
          </label>
          <label className="chat-card">
            <input type="checkbox" checked={flow.confirm} onChange={(e) => { const confirm = e.target.checked; void onFlow((now) => ({ ...(now ?? flow), confirm })); }} />
            <span><b>사용자 확인을 이 방에서 묻기</b><small>끄면 홈에서만 확인해요.</small></span>
          </label>
        </>
      )}
    </>
  );
}
