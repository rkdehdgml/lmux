import type { WfAgent, WfNode, Workflow } from "./api";
import { newId } from "./workflow";
import { josa } from "./josa";

export const SHARE_FORMAT = "lmux-workflow";
export const SHARE_MAX_BYTES = 256 * 1024;
export const SHARE_MAX_NODES = 30; // 편집기·백엔드 MAX_NODES와 같게

/** 공유용 JSON. id는 빼고(연결은 노드 순번 0부터), 계정은 `withAccount`일 때만 담는다(이메일은 개인정보). */
export function exportWorkflow(w: Workflow, withAccount: boolean): string {
  const idx = new Map(w.nodes.map((n, i) => [n.id, i]));
  const nodes = w.nodes.map(({ id: _id, account, guide: _g, ...n }) => ({ ...n, account: withAccount ? account : "" }));
  const edges = w.edges.flatMap((e) => (idx.has(e.from) && idx.has(e.to) ? [{ from: idx.get(e.from)!, to: idx.get(e.to)!, loop: e.loop }] : []));
  return JSON.stringify(
    { format: SHARE_FORMAT, version: 1, exportedAt: new Date().toISOString(), workflow: { name: w.name, env: w.env, maxRounds: w.maxRounds, nodes, edges } },
    null,
    2,
  );
}

export const exportFileName = (name: string) => `${(name.trim() || "workflow").replace(/[\\/:*?"<>|\s]+/g, "_")}.lmux-workflow.json`;

const isObj = (v: unknown): v is Record<string, unknown> => !!v && typeof v === "object" && !Array.isArray(v);
const len = (s: string) => [...s].length; // 백엔드 chars().count()와 같은 기준
export const SKILL_RE = /^(?!\.)[A-Za-z0-9._:-]{1,80}$/; // 백엔드 valid_skill_name과 같게(선행 . 금지)
export const COORD_MAX = 5000;

/** 양방향 제어·영폭·빈칸처럼 보이는 글자 등 눈에 안 보이는 문자(검토 은폐용). 줄바꿈·탭과 그림 글자 바로 뒤의 U+FE0F는 뺀다. */
const HIDDEN = /(?![\t\n\r]|(?<=\p{Extended_Pictographic})\uFE0F)[\p{Cc}\p{Cf}\p{Default_Ignorable_Code_Point}\u2800]/gu;
export const hasHidden = (s: string) => ((HIDDEN.lastIndex = 0), HIDDEN.test(s));
/** 위험 문자를 `⟦U+202E⟧`로 바꿔 보이게 한다. */
export const showHidden = (s: string) => s.replace(HIDDEN, (c) => `⟦U+${(c.codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, "0")}⟧`);

/** 이름이 겹치면 '이름 (2)', '이름 (3)'… 고유해질 때까지. 60자를 넘지 않게 본문을 줄인다. 가져온 것은 목록에서 "외부" 표시로 구분한다. */
export function uniqueImportName(name: string, taken: Set<string>): string {
  if (!taken.has(name)) return name;
  for (let k = 1; ; k++) {
    const suf = ` (${k + 1})`;
    const cand = [...name].slice(0, 60 - len(suf)).join("") + suf;
    if (!taken.has(cand)) return cand;
  }
}

/** 가져올 JSON 검사. 통과하면 새 id를 붙인 워크플로, 아니면 한국어 이유. 저장 전 미리보기용이며 최종 검증은 백엔드가 한다. */
export function parseWorkflow(text: string): { ok: true; workflow: Workflow; guideIgnored?: boolean } | { ok: false; error: string } {
  const no = (error: string) => ({ ok: false as const, error });
  if (!text.trim()) return no("내용이 비어 있어요");
  if (new TextEncoder().encode(text).length > SHARE_MAX_BYTES) return no("파일이 너무 커요(256KB 초과)");
  let j: unknown;
  try {
    j = JSON.parse(text);
  } catch {
    return no("JSON 형식이 올바르지 않아요");
  }
  if (!isObj(j) || j.format !== SHARE_FORMAT) return no(`Lmux 워크플로 파일이 아니에요(format이 "${SHARE_FORMAT}"이어야 해요)`);
  if (j.version !== 1) return no(`지원하지 않는 버전이에요(version ${String(j.version)}, 지원: 1)`);
  const w = j.workflow;
  if (!isObj(w)) return no("workflow 항목이 없어요");
  if (w.env !== "WSL" && w.env !== "Windows") return no('env는 "WSL" 또는 "Windows"여야 해요');
  if (!Array.isArray(w.nodes) || w.nodes.length < 1) return no("노드가 하나 이상 있어야 해요");
  if (w.nodes.length > SHARE_MAX_NODES) return no(`노드가 너무 많아요(${w.nodes.length}개, 상한 ${SHARE_MAX_NODES}개)`);
  const ids: string[] = [];
  const nodes: WfNode[] = [];
  let badPos = false;
  let guideIgnored = false;
  for (const [i, raw] of w.nodes.entries()) {
    if (!isObj(raw)) return no(`노드 ${i + 1}번 형식이 올바르지 않아요`);
    if (raw.agent !== "claude" && raw.agent !== "codex" && raw.agent !== "user") return no(`노드 ${i + 1}번의 agent 값을 알 수 없어요(${String(raw.agent)})`);
    const id = newId("n");
    ids.push(id);
    const n1 = i + 1;
    const field = (k: string, max: number, label: string): string | undefined => {
      const v = raw[k];
      if (v == null) return "";
      if (typeof v !== "string") { bad = `노드 ${n1}번의 ${label} 형식이 올바르지 않아요`; return undefined; }
      if (len(v) > max) { bad = `노드 ${n1}번의 ${label}${josa(label, "이", "가")} 너무 길어요(상한 ${max}자)`; return undefined; }
      return v;
    };
    let bad: string | undefined;
    const title = field("title", 40, "이름"), model = field("model", 60, "모델"), account = field("account", 254, "계정"), prompt = field("prompt", 2000, "지시문");
    if (bad) return no(bad);
    if (raw.skills != null && !Array.isArray(raw.skills)) return no(`노드 ${n1}번의 스킬 형식이 올바르지 않아요`);
    const skills = (raw.skills ?? []) as unknown[];
    if (skills.length > 30) return no(`노드 ${n1}번의 스킬이 너무 많아요(상한 30개)`);
    for (const sk of skills) if (typeof sk !== "string" || !SKILL_RE.test(sk)) return no(`노드 ${n1}번의 스킬 이름이 올바르지 않아요(영문·숫자·. _ : - 만, 첫 글자는 . 불가, 80자까지)`);
    if (raw.readonly !== undefined && typeof raw.readonly !== "boolean") return no(`노드 ${n1}번의 readonly는 true 또는 false여야 해요`);
    const x = Number(raw.x), y = Number(raw.y);
    if (raw.x == null || raw.y == null || !Number.isFinite(x) || !Number.isFinite(y)) badPos = true;
    if (typeof raw.guide === "string" && raw.guide) guideIgnored = true; // 개인 경로는 가져오지 않는다
    nodes.push({
      id,
      title: title!,
      agent: raw.agent as WfAgent,
      model: model!,
      account: account!,
      skills: skills as string[],
      readonly: raw.readonly === true,
      prompt: prompt!,
      guide: "",
      x: Math.min(COORD_MAX, Math.max(0, x)),
      y: Math.min(COORD_MAX, Math.max(0, y)),
    });
  }
  if (badPos) nodes.forEach((n, i) => ((n.x = 410), (n.y = 30 + i * 115))); // 좌표가 비정상이면 전체 자동 재배치
  const edgesIn = Array.isArray(w.edges) ? w.edges : [];
  const edges = [];
  for (const [i, e] of edgesIn.entries()) {
    if (!isObj(e) || !Number.isInteger(e.from) || !Number.isInteger(e.to) || ids[e.from as number] == null || ids[e.to as number] == null)
      return no(`연결 ${i + 1}번이 없는 노드를 가리켜요`);
    edges.push({ from: ids[e.from as number], to: ids[e.to as number], loop: e.loop === true });
  }
  const name = typeof w.name === "string" ? w.name : "";
  if (len(name) > 60) return no("워크플로 이름이 너무 길어요(상한 60자)");
  const maxRounds = Number(w.maxRounds);
  return {
    ok: true,
    ...(guideIgnored ? { guideIgnored } : {}),
    workflow: { id: newId("w"), name, env: w.env, maxRounds: Number.isInteger(maxRounds) ? Math.min(10, Math.max(1, maxRounds)) : 3, nodes, edges },
  };
}
