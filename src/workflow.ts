import type { WfAgent, WfEdge, WfEnv, WfNode, Workflow, WorkflowRun } from "./api";
import { GRAPH_LANE, graphLoops } from "./loopRoute";

/** 시안(Workflow-proto.html)의 순수 함수를 옮긴 것. 화면 없이 시험한다. */

export const AGENT_NAME: Record<WfAgent, string> = { claude: "Claude", codex: "Codex", user: "사용자" };
export const NODE_W = 170;
export const NODE_H = 68;
export const MAX_NODES = 30;

export const forward = (w: Pick<Workflow, "edges">): WfEdge[] => w.edges.filter((e) => !e.loop);

/** 앞으로 가는 연결만 따라 `from`에서 `to`에 닿을 수 있는지. */
function reaches(w: Pick<Workflow, "edges">, from: string, to: string): boolean {
  const seen = new Set([from]);
  const stack = [from];
  while (stack.length) {
    const x = stack.pop()!;
    if (x === to) return true;
    for (const e of forward(w)) {
      if (e.from === x && !seen.has(e.to)) {
        seen.add(e.to);
        stack.push(e.to);
      }
    }
  }
  return false;
}

/** `from`→`to` 연결을 걸면 무엇이 되는지. 자기 연결·중복은 null.
 *  `to`에서 앞으로 가면 `from`에 닿는다(순환이 될 연결)면 되돌림 `loop`, 아니면 `fwd`. */
export function classifyLink(w: Pick<Workflow, "edges">, from: string, to: string): "fwd" | "loop" | null {
  if (from === to || w.edges.some((e) => e.from === from && e.to === to)) return null;
  return reaches(w, to, from) ? "loop" : "fwd";
}

/** 연결을 더한 새 워크플로(걸 수 없으면 입력 그대로). */
export function addEdge(w: Workflow, from: string, to: string): Workflow {
  const kind = classifyLink(w, from, to);
  return kind ? { ...w, edges: [...w.edges, { from, to, loop: kind === "loop" }] } : w;
}

/** 없는 노드로 가는 연결과, 앞 경로가 끊겨 더는 성립하지 않는 되돌림 연결을 뺀다(Rust 검증과 같은 기준). */
export function cleanEdges(w: Workflow): Workflow {
  const ids = new Set(w.nodes.map((n) => n.id));
  const fwd = w.edges.filter((e) => ids.has(e.from) && ids.has(e.to) && !e.loop);
  const base = { edges: fwd };
  const loops = w.edges.filter((e) => ids.has(e.from) && ids.has(e.to) && e.loop && reaches(base, e.to, e.from));
  const edges = [...fwd, ...loops];
  return edges.length === w.edges.length ? w : { ...w, edges };
}

export function removeNode(w: Workflow, id: string): Workflow {
  return cleanEdges({ ...w, nodes: w.nodes.filter((n) => n.id !== id) });
}

export function removeEdge(w: Workflow, index: number): Workflow {
  return cleanEdges({ ...w, edges: w.edges.filter((_, i) => i !== index) });
}

let seq = 0;
export const newId = (prefix: string) => `${prefix}${Date.now().toString(36)}${(seq++).toString(36)}${Math.floor(Math.random() * 1296).toString(36)}`;

export function newNode(agent: WfAgent, y: number): WfNode {
  return {
    id: newId("n"),
    title: agent === "user" ? "사용자 확인" : "새 단계",
    agent,
    model: "",
    account: "",
    skills: [],
    readonly: false,
    prompt: "",
    guide: "",
    x: 410,
    y,
  };
}

export function addNode(w: Workflow, agent: WfAgent): { workflow: Workflow; node: WfNode } | null {
  if (w.nodes.length >= MAX_NODES) return null;
  const maxY = Math.max(0, ...w.nodes.map((n) => n.y));
  let node = newNode(agent, maxY + 115);
  // 가져오기 좌표 상한(5000)을 넘지 않게: 아래가 꽉 차면 새 열 맨 위에 둔다
  if (node.y > 5000) node = { ...node, x: Math.min(5000, Math.max(...w.nodes.map((n) => n.x)) + 260), y: 30 };
  return { workflow: { ...w, nodes: [...w.nodes, node] }, node };
}

export function newWorkflow(env: WfEnv = "WSL"): Workflow {
  return {
    id: newId("w"),
    name: "새 워크플로",
    env,
    maxRounds: 3,
    nodes: [], // 빈 캔버스로 시작
    edges: [],
  };
}

/** 담당을 바꿀 때 따라 바뀌는 값(시안 동작): 모델은 기본으로, 읽기 전용은 Codex만, 사용자 확인은 계정·스킬 없음. */
export function setAgent(n: WfNode, agent: WfAgent): WfNode {
  return {
    ...n,
    agent,
    model: "",
    readonly: agent === "codex" ? n.readonly : false,
    account: agent === "claude" ? n.account : "", // 계정은 Claude만 쓴다
    skills: agent === "user" ? [] : n.skills,
    guide: agent === "user" ? "" : n.guide ?? "",
  };
}

/** 지침서 경로 검사(백엔드 valid_guide와 같게): 절대 경로(`X:\`·`X:/` 또는 `/`)의 .md만.
 *  드라이브 문자 뒤 외의 `:`·`~` 시작·한글 채움 문자(U+3164 등)는 거절. */
export const GUIDE_OK = (g: string) =>
  [...g].length <= 260 && /\.md$/i.test(g) && /^[A-Za-z0-9\u3131-\u3163\u3165-\u318E\uAC00-\uD7A3 ._\-:/\\()~]+$/.test(g) &&
  (/^[A-Za-z]:[\\/]/.test(g) || g.startsWith("/")) && [...g].filter((c) => c === ":").length === (g.startsWith("/") ? 0 : 1) &&
  !/^[\\/]{2}/.test(g) && !(g.startsWith("/") && g.includes("\\")) && !g.split(/[\\/]/).includes("..");

/** 저장 전 화면 검사(최종 검증은 Rust). 문제가 없으면 null. */
export function validate(w: Workflow): string | null {
  if (!w.name.trim()) return "워크플로 이름을 입력하세요";
  if (w.nodes.length < 1) return "노드가 하나 이상 있어야 해요";
  if (w.nodes.length > MAX_NODES) return `노드는 ${MAX_NODES}개까지예요`;
  if (w.nodes.some((n) => !n.title.trim())) return "이름이 빈 노드가 있어요";
  if (new Set(w.nodes.map((n) => n.id)).size !== w.nodes.length) return "노드 id가 겹쳐요";
  if (w.nodes.some((n) => n.agent === "claude" && n.readonly)) return "Claude 노드는 읽기 전용으로 할 수 없어요";
  if (w.nodes.some((n) => n.agent === "user" && (n.model || n.account || n.skills.length || n.readonly || n.guide)))
    return "사용자 확인 노드에는 모델·계정·스킬·읽기 전용·지침서를 둘 수 없어요";
  if (w.nodes.some((n) => n.guide && !GUIDE_OK(n.guide))) return "지침서는 .md 파일의 절대 경로(D:\\… 또는 /…)만 가능해요(영문·숫자·한글·공백·._-/\\()~, 260자까지, `..`·네트워크 경로 불가)";
  const bad = cleanEdges(w);
  if (bad.edges.length !== w.edges.length) return "성립하지 않는 연결이 있어요";
  if (combos(w).length === 0) return "Claude 또는 Codex 노드가 하나 이상 필요해요";
  return null;
}

// ── 세션 조합 ──
export type Combo = { agent: "claude" | "codex"; model: string; account: string; readonly: boolean };

/** 세션 = 사용자 확인이 아닌 노드 하나당 하나(노드 배열 순서). 세션 번호(0부터) = 사용자 노드를 뺀 순번. Rust `combos`와 같다. */
export const agentNodes = (w: Pick<Workflow, "nodes">): WfNode[] => w.nodes.filter((n) => n.agent !== "user");

export function combos(w: Pick<Workflow, "nodes">): Combo[] {
  return agentNodes(w).map((n) => ({ agent: n.agent as Combo["agent"], model: n.model, account: n.account, readonly: n.readonly }));
}

/** 첫 담당 노드의 세션 번호(`combos(w)` 인덱스). 되돌림 제외 그래프의 위상 순서(동률은 배열 순서)에서
 *  사용자 노드를 지나쳐 가장 먼저 오는 비-사용자 노드. */
export function firstComboIndex(w: Pick<Workflow, "nodes" | "edges">): number {
  const fw = w.edges.filter((e) => !e.loop);
  const indeg = new Map(w.nodes.map((n) => [n.id, fw.filter((e) => e.to === n.id).length]));
  const done = new Set<string>();
  let first: WfNode | undefined;
  while (done.size < w.nodes.length && !first) {
    const n = w.nodes.find((x) => !done.has(x.id) && indeg.get(x.id) === 0);
    if (!n) break; // 순환(검증이 막음)이면 배열 순서로
    done.add(n.id);
    for (const e of fw) if (e.from === n.id) indeg.set(e.to, (indeg.get(e.to) ?? 0) - 1);
    if (n.agent !== "user") first = n;
  }
  first ??= w.nodes.find((n) => n.agent !== "user");
  if (!first) return 0;
  return agentNodes(w).findIndex((n) => n.id === first.id);
}

export const comboLabel = (c: Pick<Combo, "agent" | "model" | "account">) =>
  AGENT_NAME[c.agent] + (c.model ? ` · ${c.model}` : "") + (c.account ? ` · 계정 ${c.account}` : "");

export type SessionPlan = "none" | "single" | "group" | "blocked";
/** 시작 가능한 에이전트 단계(=세션) 상한. 화면 분할 묶음(MAX_GROUP칸)과 같아 모든 단계가 한 화면에 나뉘어 보인다. */
export const MAX_SESSIONS = 8; // groups.ts MAX_GROUP과 같게
/** 세션 수 → 0 시작 불가, 1 단독 세션, 2~8 묶음(단계마다 한 칸), 9 이상 시작 막음. */
export const sessionPlan = (count: number): SessionPlan =>
  count === 0 ? "none" : count === 1 ? "single" : count <= MAX_SESSIONS ? "group" : "blocked";

export function planText(count: number): string {
  switch (sessionPlan(count)) {
    case "none":
      return "세션 없음";
    case "single":
      return "세션 1개 · 묶음 없음";
    case "group":
      return `세션 ${count}개를 띄워 ${count}분할 묶음으로 묶어요`;
    case "blocked":
      return `에이전트 단계가 ${count}개예요. ${MAX_SESSIONS}개까지만 시작할 수 있어요`;
  }
}

/** 노드 칸 아래 줄 글자. */
export function nodeSub(n: WfNode): string {
  if (n.agent === "user") return "멈추고 물음";
  return [
    AGENT_NAME[n.agent],
    n.model,
    n.account && `계정${n.account}`,
    n.skills.length && `스킬${n.skills.length}`,
    n.readonly && "읽기전용",
  ]
    .filter(Boolean)
    .join(" · ");
}

/** 적용이 확인되지 않은 설정(모델, Codex의 스킬·읽기 전용)을 쓰는 노드. */
export const unverified = (n: WfNode): boolean =>
  n.agent !== "user" && (!!n.model || (n.agent === "codex" && (n.skills.length > 0 || n.readonly)));

// ── 진행 상태 ──
export const isBad = (w: Workflow, run: Pick<WorkflowRun, "nodeState">, id: string): boolean =>
  forward(w).some((e) => e.to === id && run.nodeState[e.from] !== "done");

export type Gst = {
  done: number;
  total: number;
  /** 순서 불일치(앞 단계가 안 끝났는데 시작·완료 보고된 노드) 수 */
  bad: number;
  label: string;
  tone: "done" | "wait" | "";
  round: number;
  /** 진행 중·확인 대기인 노드 이름 */
  names: string;
};

/** 시안 `gst`. `waiting`은 그 묶음 세션의 기존 승인 대기 상태(훅). */
export function gst(run: WorkflowRun, waiting: boolean): Gst {
  const w = run.workflow;
  const ns = run.nodeState;
  const total = w.nodes.length;
  const done = w.nodes.filter((n) => ns[n.id] === "done").length;
  const running = w.nodes.filter((n) => ns[n.id] === "run");
  const asking = w.nodes.filter((n) => ns[n.id] === "ask");
  const bad = w.nodes.filter((n) => ns[n.id] && isBad(w, run, n.id)).length;
  let label: string;
  let tone: Gst["tone"] = "";
  if (run.hold) {
    // 최대 회차 초과로 멈춘 것은 완료보다 우선한다(사용자가 봐야 한다).
    label = "사용자 확인 대기";
    tone = "wait";
  } else if (total > 0 && done === total) {
    label = "완료";
    tone = "done";
  } else if (waiting) {
    label = "승인 대기";
    tone = "wait";
  } else if (asking.length) {
    label = "사용자 확인 대기";
    tone = "wait";
  } else if (running.length) label = "진행 중" + (running.length > 1 ? ` · ${running.length}개 동시` : "");
  else label = "대기";
  return {
    done,
    total,
    bad,
    label,
    tone,
    round: run.round || 1,
    names: [...running, ...asking].map((n) => n.title).join(", "),
  };
}

/** 진행 카드의 "지금 단계": 앞에서부터 처음 보는, 끝나지 않았고 이미 시작했거나 선행이 모두 끝난 노드(Rust `context_text`와 같은 기준).
 *  멈춤(`hold`)이거나 모두 끝났으면 null. `session`은 담당 세션 번호(1부터, 사용자 확인이면 null), `prev`는 앞 단계를 맡은 세션 번호들. */
export type NextStep = { no: number; node: WfNode; session: number | null; sessionId: string | null; prev: number[]; hasPred: boolean; /** forward 선행 중 아직 done이 아닌 단계 번호 */ missing: number[] };
export function nextStep(run: Pick<WorkflowRun, "workflow" | "nodeState" | "sessions" | "hold">): NextStep | null {
  const w = run.workflow;
  if (run.hold) return null;
  const list = agentNodes(w);
  const sessOf = (n: WfNode) => (n.agent === "user" ? -1 : list.findIndex((x) => x.id === n.id));
  const sameShape = run.sessions.length === list.length; // 옛 조합 기준 Run이면 세션을 가리키지 않는다
  const preds = (n: WfNode) => forward(w).filter((e) => e.to === n.id).map((e) => w.nodes.find((x) => x.id === e.from)).filter((x): x is WfNode => !!x);
  for (const [i, n] of w.nodes.entries()) {
    const st = run.nodeState[n.id];
    if (st === "done") continue;
    const ps = preds(n);
    if (!(st === "run" || st === "ask" || ps.every((p) => run.nodeState[p.id] === "done"))) continue;
    const k = sessOf(n);
    return {
      no: i + 1,
      node: n,
      session: k >= 0 ? k + 1 : null,
      sessionId: k >= 0 && sameShape ? (run.sessions[k] ?? null) : null,
      prev: [...new Set(ps.map(sessOf).filter((x) => x >= 0).map((x) => x + 1))],
      hasPred: ps.length > 0,
      missing: ps.filter((p) => run.nodeState[p.id] !== "done").map((p) => w.nodes.indexOf(p) + 1).sort((a, b) => a - b),
    };
  }
  return null;
}

/** 사람이 답할 차례. `nodeId`가 null이면 회차 한도로 멈춘 Run이다. */
export type WorkflowTurn = { run: WorkflowRun; nodeId: string | null; text: string };

/** 사용자 확인을 기다리는 단계들: 끝나지 않은 사용자 단계 중 앞 단계(되돌림 제외)가 모두 끝난 것(백엔드 `confirm_step`이 받는 조건과 같다). 멈춘 Run은 한 건만 센다. */
export function workflowTurns(runs: WorkflowRun[]): WorkflowTurn[] {
  return runs.flatMap((run): WorkflowTurn[] => {
    const w = run.workflow;
    if (run.sessions.length !== agentNodes(w).length) return []; // 옛 조합의 기록
    if (run.hold) return [{ run, nodeId: null, text: "회차 한도로 멈춤" }];
    const done = (id: string) => run.nodeState[id] === "done";
    return w.nodes
      .filter((n) => n.agent === "user" && !done(n.id))
      .filter((n) => forward(w).filter((e) => e.to === n.id).every((e) => done(e.from)))
      .map((n) => ({ run, nodeId: n.id, text: `${w.nodes.indexOf(n) + 1}단계 확인 차례` }));
  });
}

/** "마지막 보고" 문구. */
export function agoText(at: number | undefined, now: number): string {
  if (!at) return "기록 없음";
  const m = Math.max(0, Math.floor((now - at) / 60_000));
  if (m < 1) return "방금";
  if (m < 60) return `${m}분 전`;
  const h = Math.floor(m / 60);
  return h < 24 ? `${h}시간 전` : `${Math.floor(h / 24)}일 전`;
}

/** 사이드바 이름표 `이름 · 완료/전체`. 이름은 첫 낱말만(시안). */
export function chipLabel(run: WorkflowRun): string {
  const { done, total } = gst(run, false);
  return `${(run.workflow.name.trim().split(/\s+/)[0] ?? "").slice(0, 12)} · ${done}/${total}`;
}

// ── 홈 그래프 배치(가로 단계) ──
export const G = { NW: 150, NH: 46, GX: 44, GY: 14 };

export type GraphLayout = {
  width: number;
  height: number;
  pos: Record<string, [number, number]>;
  /** 노드 id → 단계(0부터) */
  levels: Record<string, number>;
  /** 되돌림 경로(`edges`의 되돌림 순서대로) */
  loops: ReturnType<typeof graphLoops>["paths"];
};

/** 앞으로 가는 연결의 가장 긴 선행 길이가 단계. 같은 단계의 노드는 세로로 쌓고 가운데 맞춘다. */
export function graphLayout(w: Workflow): GraphLayout {
  const preds = new Map<string, string[]>();
  for (const e of forward(w)) preds.set(e.to, [...(preds.get(e.to) ?? []), e.from]);
  const levels: Record<string, number> = {};
  const level = (id: string): number => {
    if (levels[id] != null) return levels[id];
    levels[id] = 0; // 잘못된 순환 데이터에서도 끝나게 한다
    const p = (preds.get(id) ?? []).map(level);
    return (levels[id] = p.length ? Math.max(...p) + 1 : 0);
  };
  w.nodes.forEach((n) => level(n.id));
  const count = Math.max(0, ...Object.values(levels)) + 1;
  const rows: WfNode[][] = Array.from({ length: count }, () => []);
  w.nodes.forEach((n) => rows[levels[n.id]].push(n));
  const widest = Math.max(1, ...rows.map((r) => r.length));
  const width = count * (G.NW + G.GX) - G.GX;
  const pos: Record<string, [number, number]> = {};
  const colH = widest * (G.NH + G.GY) - G.GY;
  rows.forEach((r, ri) => {
    const rh = r.length * (G.NH + G.GY) - G.GY;
    r.forEach((n, ci) => {
      pos[n.id] = [ri * (G.NW + G.GX), (colH - rh) / 2 + ci * (G.NH + G.GY)];
    });
  });
  const { paths: loops, lanes } = graphLoops(w.edges.filter((e) => e.loop && pos[e.from] && pos[e.to]), pos, levels, { nw: G.NW, nh: G.NH, gx: G.GX, colH });
  const height = colH + (lanes ? GRAPH_LANE.first + lanes * GRAPH_LANE.step : 0);
  return { width, height, pos, levels, loops };
}

// ── 편집기 ──
/** 편집 칸 크기에 맞춘 배율(스크롤 없이 모두 보이게). 0.1~1. */
export function fitScale(boxW: number, boxH: number, nodes: Pick<WfNode, "x" | "y">[]): number {
  if (!nodes.length) return 1;
  const mx = Math.max(...nodes.map((n) => n.x)) + NODE_W + 30;
  const my = Math.max(...nodes.map((n) => n.y)) + NODE_H + 30;
  return Math.max(0.1, Math.min(1, boxW / mx, boxH / my));
}

/** "파일 보기" 모달에 보이는 저장 내용(읽기 전용 표시). */
export function yamlText(w: Workflow): string {
  const lines = [`name: ${w.name}`, `env: ${w.env}`];
  if (w.edges.some((e) => e.loop)) lines.push(`max_rounds: ${w.maxRounds}`);
  lines.push("steps:");
  w.nodes.forEach((n, i) => {
    const after = forward(w).filter((e) => e.to === n.id).map((e) => e.from);
    const back = w.edges.filter((e) => e.loop && e.to === n.id).map((e) => e.from);
    lines.push(`  - id: ${n.id}`, `    no: ${i + 1}`, `    title: ${n.title}`, `    pos: [${Math.round(n.x)}, ${Math.round(n.y)}]`);
    if (n.agent === "user") lines.push("    confirm: true");
    else {
      lines.push(`    agent: ${n.agent}`, `    model: ${n.model || "기본"}`);
      if (n.skills.length) lines.push(`    skills: [${n.skills.join(", ")}]`);
      if (n.account) lines.push(`    account: ${n.account}`);
      if (n.readonly) lines.push("    readonly: true");
      if (n.guide) lines.push(`    guide: ${JSON.stringify(n.guide)}`);
    }
    if (n.prompt) lines.push(`    prompt: ${JSON.stringify(n.prompt)}`);
    if (after.length) lines.push(`    after: [${after.join(", ")}]`);
    if (back.length) lines.push(`    loop_back_from: [${back.join(", ")}]`);
  });
  return lines.join("\n");
}

export const ENV_LABEL: Record<WfEnv, string> = { WSL: "WSL (Ubuntu)", Windows: "Windows (PowerShell)" };

/** 실행 환경에 맞는 셸 id. WSL이면 `wsl:`로 시작하는 셸(프로젝트 기본 셸이 WSL이면 그것), Windows면 그 밖의 셸(프로젝트 기본 셸이 Windows면 그것). 없으면 undefined. */
export function shellForEnv(env: WfEnv, shells: { id: string }[], preferred?: string): string | undefined {
  const ok = (id: string) => (env === "WSL" ? id.startsWith("wsl:") : !id.startsWith("wsl:"));
  if (preferred && ok(preferred) && shells.some((s) => s.id === preferred)) return preferred;
  return shells.find((s) => ok(s.id))?.id;
}
