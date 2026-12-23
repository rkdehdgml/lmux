import { createPortal } from "react-dom";
import { type PointerEvent as RPointerEvent, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, type AgentOptions, type WfAgent, type WfNode, type Workflow } from "./api";
import { Dialog } from "./Dialog";
import {
  addEdge, addNode, AGENT_NAME, classifyLink, combos, comboLabel, ENV_LABEL, fitScale, MAX_SESSIONS, NODE_H, NODE_W,
  planText, removeEdge, removeNode, sessionPlan, setAgent, unverified, validate, yamlText,
} from "./workflow";
import { COORD_MAX } from "./workflowJson";
import { type Point, routeEdge, type Rect } from "./edgeRoute";
import { routeLoops } from "./loopRoute";
import { AccountSelect, ModelSelect, SkillPicker } from "./WorkflowPickers";
import "./homeTabs.css";

type Props = { workflow: Workflow; onChange: (w: Workflow) => void };

const Tag = () => <span className="wf-tag new">적용 확인 전</span>;

/** 고정 간선 경로. 앞으로 가는 연결은 곡선, 되돌림은 서로 겹치지 않는 전용 길. */
function edgeRoutes(w: Pick<Workflow, "nodes" | "edges">): { i: number; loop: boolean; d: string; pts: Point[] }[] {
  const rects: Record<string, Rect> = Object.fromEntries(w.nodes.map((n) => [n.id, { x: n.x, y: n.y, w: NODE_W, h: NODE_H }]));
  const edges = w.edges.map((e, i) => ({ ...e, i })).filter((e) => rects[e.from] && rects[e.to]);
  const forward = edges.filter((e) => !e.loop).map((e) => {
    const A = rects[e.from], B = rects[e.to];
    const others = Object.values(rects).filter((r) => r !== A && r !== B);
    return { i: e.i, loop: false, ...routeEdge({ x: A.x + NODE_W / 2, y: A.y + NODE_H }, { x: B.x + NODE_W / 2, y: B.y }, others) };
  });
  const loops = edges.filter((e) => e.loop);
  return [...forward, ...routeLoops(loops, rects, forward.map((f) => f.pts)).map((p, k) => ({ i: loops[k].i, loop: true, ...p }))];
}

/** 노드 편집기: 끌어 옮기기, 포트를 끌어 연결(또는 포트 클릭 후 노드 클릭), 되돌림 점선, 자동 맞춤, 오른쪽 노드 패널. */
export function WorkflowEditor({ workflow: w, onChange }: Props) {
  const [sel, setSel] = useState<string | null>(null);
  const [from, setFrom] = useState<string | null>(null); // 클릭 연결 중인 시작 노드
  const [tmp, setTmp] = useState<{ from: string; x: number; y: number } | null>(null);
  const [ptr, setPtr] = useState<{ x: number; y: number } | null>(null); // 클릭 연결 중 포인터 위치(캔버스 좌표)
  const [drop, setDrop] = useState<string | null>(null);
  const [showFile, setShowFile] = useState(false);
  const [error, setError] = useState<string>();
  const [scale, setScale] = useState(1);
  const [pan, setPan] = useState<[number, number]>([0, 0]); // 마우스 휠 확대·축소와 빈 곳 끌기로 옮긴 위치
  const viewRef = useRef({ scale: 1, pan: [0, 0] as [number, number] });
  viewRef.current = { scale, pan };
  const [accounts, setAccounts] = useState<string[]>([]);
  const [opts, setOpts] = useState<AgentOptions | null>(null);
  const [optState, setOptState] = useState<{ loading: boolean; error?: string }>({ loading: true });
  const optSeq = useRef(0);
  const dragged = useRef(false);
  /** 진행 중인 포트 끌기의 정리 함수(언마운트 때 window·요소 리스너를 남기지 않는다). */
  const linkEnd = useRef<(() => void) | null>(null);
  useEffect(() => () => linkEnd.current?.(), []);
  const box = useRef<HTMLDivElement>(null);
  const inner = useRef<HTMLDivElement>(null);
  const wRef = useRef(w);
  wRef.current = w;

  useEffect(() => {
    api.claudeSwitchList().then((l) => setAccounts([...new Set(l.flatMap((i) => i.saved))]), () => {});
  }, []);
  // 이 PC에 설치된 모델·스킬·계정. 실행 환경이 바뀌면 다시 불러온다(늦게 온 이전 응답은 버린다).
  const loadOpts = (env: Workflow["env"]) => {
    const n = ++optSeq.current;
    setOpts(null); // 이전 환경 목록은 비운다(노드 선택값은 그대로)
    setOptState({ loading: true });
    api.agentOptions(env).then(
      (o) => { if (n === optSeq.current) { setOpts(o); setOptState({ loading: false }); } },
      (e) => { if (n === optSeq.current) setOpts(null), setOptState({ loading: false, error: String(e) }); },
    );
  };
  useEffect(() => loadOpts(w.env), [w.env]);
  // 자동 맞춤: 노드를 옮기거나 창 크기가 바뀌면 스크롤 없이 모두 보이게 배율을 다시 계산한다.
  const refit = () => {
    const el = box.current;
    const ns = wRef.current.nodes;
    if (!el || !el.clientWidth || !el.clientHeight) return; // 창이 아직 배치되기 전이면 건너뛴다(크기가 잡히면 다시 맞춘다)
    // 노드가 모인 영역에 딱 맞게: 가장 왼쪽·위 노드를 모서리에서 20px 안쪽으로 가져온다
    // 노드 바깥으로 도는 되돌림 선도 잘리지 않게 함께 넣는다
    const lp = edgeRoutes(wRef.current).filter((r) => r.loop).flatMap((r) => r.pts);
    const minX = ns.length ? Math.min(...ns.map((n) => n.x), ...lp.map((p) => p.x)) : 0, minY = ns.length ? Math.min(...ns.map((n) => n.y), ...lp.map((p) => p.y)) : 0;
    const maxX = ns.length ? Math.max(...ns.map((n) => n.x), ...lp.map((p) => p.x - NODE_W)) : 0, maxY = ns.length ? Math.max(...ns.map((n) => n.y), ...lp.map((p) => p.y - NODE_H)) : 0;
    const sc = fitScale(el.clientWidth - 20, el.clientHeight - 20, ns.length ? [{ x: maxX - minX, y: maxY - minY }] : []);
    setScale(sc);
    // 노드 묶음을 캔버스 가운데에 둔다
    const bw = (maxX - minX + NODE_W) * sc, bh = (maxY - minY + NODE_H) * sc;
    setPan([Math.max(20, (el.clientWidth - bw) / 2) - minX * sc, Math.max(20, (el.clientHeight - bh) / 2) - minY * sc]);
  };
  // 노드를 끌 때마다 맞추면 확대 상태가 풀리므로, 노드 수가 바뀔 때만 자동 맞춤한다.
  useLayoutEffect(refit, [w.nodes.length]);
  // 휠: 커서 위치를 기준으로 확대·축소(0.2~2.5배). 기본 스크롤을 막으려고 passive:false로 직접 등록한다.
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const { scale: s, pan: [tx, ty] } = viewRef.current;
      const ns = Math.min(2.5, Math.max(0.1, s * Math.exp(-e.deltaY * 0.0015)));
      const r = el.getBoundingClientRect();
      const cx = e.clientX - r.left, cy = e.clientY - r.top;
      setScale(ns);
      setPan([cx - ((cx - tx) / s) * ns, cy - ((cy - ty) / s) * ns]);
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, []);
  // 빈 곳을 끌면 화면 이동
  const startPan = (e: RPointerEvent) => {
    if ((e.target as HTMLElement).closest("[data-nid], .wf-zoom")) return;
    setFrom(null); // 빈 곳 클릭은 연결 취소
    const sx = e.clientX, sy = e.clientY, [ox, oy] = viewRef.current.pan;
    const move = (ev: PointerEvent) => setPan([ox + ev.clientX - sx, oy + ev.clientY - sy]);
    const up = () => { window.removeEventListener("pointermove", move); window.removeEventListener("pointerup", up); window.removeEventListener("pointercancel", up); };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", up);
  };
  useEffect(() => {
    // 창이 열리며 칸 크기가 정해지거나 바뀌면 다시 맞춘다(처음 크기 0일 때 10%로 줄던 문제)
    const el = box.current;
    const ro = typeof ResizeObserver === "function" && el ? new ResizeObserver(() => refit()) : null;
    if (el && ro) ro.observe(el);
    window.addEventListener("resize", refit);
    return () => { ro?.disconnect(); window.removeEventListener("resize", refit); };
  }, []);

  // 연결 대기 중: 임시 선이 포인터를 따라오고, Esc로 취소
  useEffect(() => {
    if (!from) return void setPtr(null);
    let frame = 0;
    let last: PointerEvent | null = null;
    const paint = () => {
      frame = 0;
      const r = inner.current?.getBoundingClientRect();
      if (!r || !last) return;
      const sc = viewRef.current.scale || 1;
      setPtr({ x: ((last.clientX || 0) - r.left) / sc, y: ((last.clientY || 0) - r.top) / sc });
    };
    // 임시선 갱신은 프레임당 한 번만
    const mv = (e: PointerEvent) => { last = e; if (!frame) frame = requestAnimationFrame(paint); };
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault(); // 연결만 취소한다. 막지 않으면 편집 창까지 닫힌다
      setFrom(null);
    };
    window.addEventListener("pointermove", mv);
    window.addEventListener("keydown", key);
    return () => { cancelAnimationFrame(frame); window.removeEventListener("pointermove", mv); window.removeEventListener("keydown", key); };
  }, [from]);

  const node = w.nodes.find((n) => n.id === sel) ?? null;
  const set = (patch: Partial<Workflow>) => onChange({ ...w, ...patch });
  const setNode = (id: string, patch: Partial<WfNode>) => set({ nodes: w.nodes.map((n) => (n.id === id ? { ...n, ...patch } : n)) });
  const point = (e: { clientX: number; clientY: number }): [number, number] => {
    const r = inner.current!.getBoundingClientRect();
    return [(e.clientX - r.left) / scale, (e.clientY - r.top) / scale];
  };
  const nodeAt = (e: { clientX: number; clientY: number }): string | null =>
    (typeof document.elementFromPoint === "function" ? document.elementFromPoint(e.clientX, e.clientY) : null)
      ?.closest<HTMLElement>("[data-nid]")?.dataset.nid ?? null;

  const connect = (a: string, b: string) => {
    const next = addEdge(wRef.current, a, b);
    if (next === wRef.current) return false;
    onChange(next);
    return true;
  };

  // 노드 끌기
  const startDrag = (e: RPointerEvent, n: WfNode) => {
    if ((e.target as HTMLElement).closest(".wf-port")) return;
    const el = e.currentTarget as HTMLElement;
    const sx = e.clientX, sy = e.clientY, ox = n.x, oy = n.y;
    let moved = false;
    dragged.current = false;
    el.setPointerCapture?.(e.pointerId);
    const move = (ev: PointerEvent) => {
      const dx = (ev.clientX - sx) / scale, dy = (ev.clientY - sy) / scale;
      if (!moved && Math.abs(dx) + Math.abs(dy) <= 3) return;
      moved = true;
      dragged.current = true; // 끌고 난 뒤 이어지는 click이 연결을 만들거나 지우지 않게
      const cur = wRef.current;
      onChange({ ...cur, nodes: cur.nodes.map((x) => (x.id === n.id ? { ...x, x: Math.min(COORD_MAX, Math.max(0, ox + dx)), y: Math.min(COORD_MAX, Math.max(0, oy + dy)) } : x)) });
    };
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  };

  // 포트 끌기: 다른 노드 위에 놓으면 연결. 거의 안 움직였으면 클릭 연결 모드를 켠다/끈다.
  const startLink = (e: RPointerEvent, id: string) => {
    e.preventDefault();
    e.stopPropagation();
    linkEnd.current?.();
    const el = e.currentTarget as HTMLElement;
    const sx = e.clientX, sy = e.clientY;
    let moved = false;
    el.setPointerCapture?.(e.pointerId);
    let frame = 0;
    let last: PointerEvent | null = null;
    const paint = () => {
      frame = 0;
      if (!last) return;
      const ev = last;
      const [x, y] = point(ev);
      setTmp({ from: id, x, y });
      const t = nodeAt(ev);
      const ok = t && classifyLink(wRef.current, id, t) ? t : null;
      setDrop(ok);
      if (ok) {
        const B = wRef.current.nodes.find((n) => n.id === ok)!;
        setTmp({ from: id, x: B.x + NODE_W / 2, y: B.y }); // 놓을 수 있는 노드의 위 점에 선을 붙인다
      }
    };
    const move = (ev: PointerEvent) => {
      if (Math.abs(ev.clientX - sx) + Math.abs(ev.clientY - sy) > 4) moved = true;
      if (!moved) return;
      last = ev; // 임시선 갱신은 프레임당 한 번만
      if (!frame) frame = requestAnimationFrame(paint);
    };
    const end = () => {
      linkEnd.current = null;
      cancelAnimationFrame(frame);
      frame = 0;
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", end);
      el.removeEventListener("lostpointercapture", end);
      window.removeEventListener("keydown", esc);
      try { el.releasePointerCapture?.(e.pointerId); } catch { /* 이미 풀렸다 */ }
      setTmp(null);
      setDrop(null);
    };
    const up = (ev: PointerEvent) => {
      end();
      if (!moved) return setFrom((f) => (f === id ? null : id));
      const t = nodeAt(ev);
      if (t && connect(id, t)) setSel(id);
      setFrom(null);
    };
    // 끄는 중 Esc는 연결을 확정하지 않고 끌기를 취소한다(이어지는 pointerup도 무시)
    const esc = (ev: KeyboardEvent) => { if (ev.key === "Escape") { ev.preventDefault(); end(); setFrom(null); } };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", end);
    el.addEventListener("lostpointercapture", end);
    window.addEventListener("keydown", esc);
    linkEnd.current = end;
  };

  const add = (agent: WfAgent) => {
    const r = addNode(w, agent);
    if (!r) return setError("노드는 30개까지예요");
    setError(undefined);
    onChange(r.workflow);
    setSel(r.node.id);
  };
  const title = (id: string) => w.nodes.find((n) => n.id === id)?.title ?? "";
  const edgeRows = node ? w.edges.map((e, i) => ({ e, i })) : [];
  const cs = combos(w);
  const plan = sessionPlan(cs.length);
  const maxX = Math.max(...w.nodes.map((n) => n.x), 0), maxY = Math.max(...w.nodes.map((n) => n.y), 0);

  const rects = (...skip: string[]): Rect[] => w.nodes.filter((n) => !skip.includes(n.id)).map((n) => ({ x: n.x, y: n.y, w: NODE_W, h: NODE_H }));

  // 고정 간선 경로는 노드·간선이 바뀔 때만 다시 계산한다(임시선이 움직일 때마다 전부 다시 계산하지 않게)
  const edgePaths = useMemo(() => edgeRoutes({ nodes: w.nodes, edges: w.edges }), [w.nodes, w.edges]);

  return (
    <div className="wf-editor">
      <div className="wf-ed">
        <div className="wf-cvw">
          <div className="wf-tb">
            <input className="input" aria-label="워크플로 이름" maxLength={60} value={w.name} onChange={(e) => set({ name: e.target.value })} style={{ width: 210 }} />
            <label className="dim wf-inline">
              실행 환경
              <select className="input" aria-label="실행 환경" value={w.env} onChange={(e) => set({ env: e.target.value as Workflow["env"] })}>
                {(["WSL", "Windows"] as const).map((v) => (
                  <option key={v} value={v}>{ENV_LABEL[v]}</option>
                ))}
              </select>
            </label>
            {w.edges.some((e) => e.loop) && (
              <label className="dim wf-inline">
                되돌림 최대
                <select className="input" aria-label="되돌림 최대 회차" value={w.maxRounds} onChange={(e) => set({ maxRounds: Number(e.target.value) })}>
                  {Array.from({ length: 10 }, (_, i) => i + 1).map((v) => (
                    <option key={v} value={v}>{v}회차</option>
                  ))}
                </select>
              </label>
            )}
            <span style={{ flex: 1 }} />
            <button type="button" className="btn" onClick={() => { setFrom(null); setShowFile(true); }}>📄 파일 보기</button>
            <button type="button" className="btn" onClick={() => add("claude")}>＋ Claude</button>
            <button type="button" className="btn" onClick={() => add("codex")}>＋ Codex</button>
            <button type="button" className="btn" onClick={() => add("user")}>＋ 사용자 확인</button>
          </div>
          <div className="wf-hint dim">
            {from ? (
              <span className="warn">연결 중: 이어 줄 노드를 클릭하세요(포트를 다시 누르면 취소)</span>
            ) : (
              <>노드를 끌어 옮깁니다. 노드 아래 파란 점(출력)을 <b>끌어서 다른 노드의 위 파란 점(입력)에 놓으면</b> 선이 이어져요(노드 몸통에 놓아도 돼요). 여러 노드로 갈라지거나 한 노드로 모일 수 있고, 뒤→앞 연결은 되돌림(점선)이 돼요.</>
            )}
          </div>
          {error && <div className="dialog-error" role="alert">{error}</div>}
          <div className="wf-cv" ref={box} onPointerDown={startPan}>
            <div className="wf-cvi" ref={inner} style={{ transform: `translate(${pan[0]}px, ${pan[1]}px) scale(${scale})` }} data-scale={scale}>
              <svg className="wf-eg" width={maxX + NODE_W + 60} height={maxY + NODE_H + 60}>
                <defs>
                  <marker id="wf-ar" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path className="wf-arrow" d="M0 0L10 5L0 10z" /></marker>
                  <marker id="wf-ar-l" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path className="wf-arrow loop" d="M0 0L10 5L0 10z" /></marker>
                </defs>
                {edgePaths.map((p) => (
                  <path key={p.i} className={p.loop ? "wf-edge loop" : "wf-edge"} markerEnd={p.loop ? "url(#wf-ar-l)" : "url(#wf-ar)"} d={p.d} />
                ))}
                {(() => {
                  const t = tmp ?? (from && ptr ? { from, ...ptr } : null);
                  const A = t && w.nodes.find((n) => n.id === t.from);
                  if (!t || !A) return null;
                  const r = routeEdge({ x: A.x + NODE_W / 2, y: A.y + NODE_H }, { x: t.x, y: t.y }, rects(A.id, drop ?? ""), { free: true });
                  return <path className="wf-edge tmp" d={r.d} />;
                })()}
              </svg>
              {w.nodes.map((n, i) => (
                <div
                  key={n.id}
                  data-nid={n.id}
                  data-testid={`node-${n.id}`}
                  className={`wf-nd ${n.agent}${sel === n.id ? " sel" : ""}${from === n.id ? " from" : ""}${drop === n.id ? " drop" : ""}`}
                  style={{ left: n.x, top: n.y }}
                  onPointerDown={(e) => startDrag(e, n)}
                  onClick={() => {
                    const wasDrag = dragged.current;
                    dragged.current = false;
                    if (from && from !== n.id && !wasDrag) {
                      // 이미 이어진 둘이면(시작 점 → 끝 점 클릭) 선을 지운다
                      const i = wRef.current.edges.findIndex((x) => x.from === from && x.to === n.id);
                      if (i >= 0) onChange(removeEdge(wRef.current, i));
                      else connect(from, n.id);
                      setFrom(null);
                    }
                    setSel(n.id);
                  }}
                >
                  <div className="wf-ag dim">
                    <span className="wf-no">{i + 1}</span>
                    {AGENT_NAME[n.agent]}
                    {n.readonly ? " · 읽기전용" : ""}
                    {n.account && n.agent !== "user" ? ` · 계정${n.account}` : ""}
                  </div>
                  <b>{n.title}</b>
                  <div className="wf-sm dim">
                    {n.agent === "user" ? "멈추고 물음" : `${n.model || "기본"}${n.skills.length ? ` · 스킬 ${n.skills.length}` : ""}${unverified(n) ? " · ⚠확인 전" : ""}`}
                  </div>
                  <span className="wf-in" data-testid={`in-${n.id}`} aria-label={`${n.title} 입력점`} title="여기에 놓으면 이 노드로 연결돼요" />
                  <span className="wf-port" title="여기서 연결 시작 → 다른 노드를 클릭하거나 끌어서 놓기" aria-label={`${n.title} 연결 시작`} role="button" onPointerDown={(e) => startLink(e, n.id)} />
                </div>
              ))}
            </div>
            <button type="button" className="btn wf-zoom" title="휠로 확대·축소, 빈 곳을 끌면 이동. 누르면 전체 맞춤" onClick={refit}>{Math.round(scale * 100)}% · 맞춤</button>
          </div>
        </div>
        <div className="wf-panel" aria-label="단계 설정">
          <h4>
            단계 설정{node ? ` · 단계 ${w.nodes.indexOf(node) + 1}` : ""} <span className="dim">(lmuxctl step 번호)</span>
          </h4>
          {!node ? (
            <div className="dim">노드를 클릭하면 여기서 설정해요.</div>
          ) : (
            <>
              <div className="field">
                <label htmlFor="wf-t">이름</label>
                <input id="wf-t" className="input" maxLength={40} value={node.title} onChange={(e) => setNode(node.id, { title: e.target.value })} />
              </div>
              <div className="field">
                <label htmlFor="wf-a">담당</label>
                <select id="wf-a" className="input" value={node.agent} onChange={(e) => onChange({ ...w, nodes: w.nodes.map((n) => (n.id === node.id ? setAgent(n, e.target.value as WfAgent) : n)) })}>
                  <option value="claude">Claude</option>
                  <option value="codex">Codex</option>
                  <option value="user">사용자 확인(멈춤)</option>
                </select>
              </div>
              <div className="field">
                <label htmlFor="wf-p">{node.agent === "user" ? "사용자에게 물을 내용" : "지시문"}</label>
                <textarea id="wf-p" className="input wf-prompt" rows={8} maxLength={2000} placeholder={node.agent === "user" ? "예: 이 결과로 진행할까요? 승인하면 다음 단계로 가요" : "이 단계에서 시킬 일"} value={node.prompt} onChange={(e) => setNode(node.id, { prompt: e.target.value })} />
              </div>
              <div className="field">
                <label>연결</label>
                {edgeRows.filter((o) => o.e.to === node.id).map((o) => (
                  <div className="wf-edgerow" key={o.i}>{o.e.loop ? "↩ 되돌림 ← " : "← "}{title(o.e.from)}<button type="button" className="link-btn" aria-label="연결 지우기" onClick={() => onChange(removeEdge(w, o.i))}>✕</button></div>
                ))}
                {!edgeRows.some((o) => o.e.to === node.id) && <div className="dim">앞 단계 없음(시작)</div>}
                {edgeRows.filter((o) => o.e.from === node.id).map((o) => (
                  <div className="wf-edgerow" key={o.i}>{o.e.loop ? "↩ 되돌림 → " : "→ "}{title(o.e.to)}<button type="button" className="link-btn" aria-label="연결 지우기" onClick={() => onChange(removeEdge(w, o.i))}>✕</button></div>
                ))}
              </div>
              {node.agent !== "user" && (
                <details key={node.id} className="wf-more" ref={(el) => { if (el && node.guide && validate(w)?.startsWith("지침서")) el.open = true; }}>
                  <summary>
                    세부 설정
                    <span className="dim">
                      {[node.model && `모델 ${node.model}`, node.account && "계정 지정", node.skills.length && `스킬 ${node.skills.length}개`, node.readonly && "읽기 전용", node.guide && "지침서"]
                        .filter(Boolean).map((t) => ` · ${t}`).join("")}
                    </span>
                  </summary>
                  <div className="field">
                    <label htmlFor="wf-m">모델 <Tag /></label>
                    <ModelSelect key={node.id + node.agent} id="wf-m" agent={node.agent} value={node.model} models={opts?.[node.agent as "claude" | "codex"].models ?? []} onChange={(v) => setNode(node.id, { model: v })} />
                    <span className="hint dim">에이전트·모델·계정이 다르면 세션이 따로 떠요. 직접 입력은 영문·숫자와 . _ : / - 만 쓸 수 있어요.</span>
                  </div>
                  {node.agent === "claude" && (
                    <div className="field">
                      <label htmlFor="wf-ac">계정 <span className="dim">(고정 · 자동 전환 없음)</span></label>
                      <AccountSelect id="wf-ac" value={node.account} accounts={[...new Set([...(opts?.claude.accounts ?? []), ...accounts])]} onChange={(v) => setNode(node.id, { account: v })} />
                    </div>
                  )}
                  <div className="field">
                    <label>사용할 스킬 {node.agent === "codex" && <Tag />}</label>
                    <SkillPicker key={node.id + node.agent} value={node.skills} skills={opts?.[node.agent as "claude" | "codex"].skills ?? []} onChange={(v) => setNode(node.id, { skills: v })} />
                    <span className="hint dim">{node.agent === "codex" ? "Codex의 스킬 지정 방식은 미확인이에요." : "지시문에 \"이 스킬을 먼저 읽어라\"가 붙어요(제안)."}</span>
                  </div>
                  <div className="hint dim" data-testid="opt-status">
                    {optState.loading ? "이 PC의 목록을 불러오는 중…" : optState.error ? `목록을 불러오지 못했어요: ${optState.error}(직접 입력은 가능해요)` : "이 PC에서 불러온 목록이에요."}
                    {opts?.warnings.map((m, k) => <div key={k}>⚠ {m}</div>)}
                    {" "}<button type="button" className="link-btn" onClick={() => loadOpts(w.env)}>새로고침</button>
                  </div>
                  {node.agent === "codex" && (
                    <label className="wf-ck">
                      <input type="checkbox" checked={node.readonly} onChange={(e) => setNode(node.id, { readonly: e.target.checked })} /> 읽기 전용(수정 금지) <Tag />
                    </label>
                  )}
                  <div className="field">
                    <label>지침서(.md)</label>
                    <div className="dim" data-testid="wf-guide">{node.guide || "지정 안 함"}</div>
                    <div>
                      <button type="button" className="btn" onClick={async () => {
                        const f = await open({ multiple: false, title: "지침서 선택", filters: [{ name: "지침서", extensions: ["md"] }] }).catch(() => null);
                        if (typeof f === "string" && f) setNode(node.id, { guide: f });
                      }}>찾아보기</button>
                      {node.guide && <button type="button" className="btn" onClick={() => setNode(node.id, { guide: "" })}>지정 해제</button>}
                    </div>
                    <span className="hint dim">이 단계를 맡은 에이전트가 `lmuxctl context`로 경로를 받아 먼저 읽고 따라요(내용은 넣지 않아요). 절대 경로만 가능해요.</span>
                  </div>
                </details>
              )}
              <button type="button" className="btn danger" onClick={() => { onChange(removeNode(w, node.id)); setSel(null); setFrom(null); }}>이 노드 삭제</button>
            </>
          )}
        </div>
      </div>
      <p className={`tip${plan === "blocked" || plan === "none" ? " warn" : ""}`} data-testid="plan">
        <b>{planText(cs.length)}</b>
        {cs.length > 0 && <> — {cs.map(comboLabel).join(" · ")}</>}
        {plan === "blocked" && <><br />에이전트 단계를 {MAX_SESSIONS}개 이하로 줄여야 시작할 수 있어요.</>}
        {plan === "none" && <><br />Claude 또는 Codex 노드가 하나 이상 있어야 시작할 수 있어요.</>}
      </p>
      <p className="tip">※ 편집한 내용은 <b>새로 시작하는 묶음</b>부터 적용되고, 진행 중인 묶음은 시작 당시 정의를 유지해요. 실행 순서는 선이 정하며, 갈라진 가지는 "동시에 해도 된다"는 표시일 뿐 Lmux가 자동 실행하지 않아요.</p>
      <p className="tip">※ <b>되돌림</b>: 뒤 노드에서 앞 노드로 연결하면 점선(↩)이 돼요. 그 노드를 다시 시작하면 <b>회차</b>가 올라가고, 최대 회차를 넘으면 사용자 확인을 기다려요. 자동으로 되돌려 실행하지는 않아요.</p>
      {showFile && createPortal(
        <Dialog title="저장될 내용" description="앱 데이터 폴더에 저장돼요(프로젝트 폴더에는 아무것도 만들지 않아요)" submit="닫기" onClose={() => setShowFile(false)} onSubmit={async () => setShowFile(false)}>
          <pre className="wf-yaml">{yamlText(w)}</pre>
        </Dialog>,
        document.body,
      )}
    </div>
  );
}
