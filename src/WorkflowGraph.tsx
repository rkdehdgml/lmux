import type { WorkflowRun } from "./api";
import { AGENT_NAME, G, graphLayout, isBad } from "./workflow";

const MARK = { done: "✓", run: "●", ask: "?" } as const;
const SUB = { done: " · 완료", run: " · 진행 중", ask: " · 확인 대기" } as const;

/** 홈의 가로 진행 그래프(SVG). 분기는 갈라짐, 합류는 모임, 되돌림은 점선. */
export function WorkflowGraph({ run, label }: { run: Pick<WorkflowRun, "workflow" | "nodeState">; label?: string }) {
  const w = run.workflow;
  const L = graphLayout(w);
  const fwd = w.edges.filter((e) => !e.loop);
  return (
    <svg className="wf-graph" viewBox={`0 0 ${L.width} ${L.height}`} width={L.width} role="img" aria-label={label ?? `${w.name} 진행 그래프`}>
      {fwd.map((e, i) => {
        const A = L.pos[e.from], B = L.pos[e.to];
        if (!A || !B) return null;
        const x1 = A[0] + G.NW, y1 = A[1] + G.NH / 2, x2 = B[0], y2 = B[1] + G.NH / 2, m = (x2 - x1) / 2;
        return <path key={i} className="wf-ge" d={`M${x1} ${y1} C${x1 + m} ${y1},${x2 - m} ${y2},${x2} ${y2}`} />;
      })}
      {w.edges.filter((e) => e.loop).map((e, i) => {
        const A = L.pos[e.from], B = L.pos[e.to];
        if (!A || !B) return null;
        const x1 = A[0] + G.NW / 2, y1 = A[1] + G.NH, x2 = B[0] + G.NW / 2, y2 = B[1] + G.NH;
        return (
          <g key={`l${i}`}>
            <path className="wf-ge loop" d={`M${x1} ${y1} C${x1} ${y1 + 34},${x2} ${y2 + 34},${x2} ${y2}`} />
            <text className="wf-gs loop" x={(x1 + x2) / 2 - 14} y={Math.max(y1, y2) + 28}>↩ 되돌림</text>
          </g>
        );
      })}
      {w.nodes.map((n, i) => {
        const [x, y] = L.pos[n.id];
        const st = run.nodeState[n.id] ?? "";
        const bad = !!st && isBad(w, run as WorkflowRun, n.id);
        return (
          <g key={n.id} data-node={n.id} data-state={st}>
            <rect className={`wf-gn ${st} ${bad ? "bad" : ""}`} x={x} y={y} width={G.NW} height={G.NH} rx={9} />
            <text className="wf-gt" x={x + 10} y={y + 19}>{`${i + 1} ${n.title.slice(0, 9)}`}</text>
            <text className="wf-gs" x={x + 10} y={y + 36}>{AGENT_NAME[n.agent] + (st ? SUB[st] : "") + (bad ? " · ⚠순서" : "")}</text>
            <text className={`wf-gm ${st}`} x={x + G.NW - 18} y={y + 19}>{st ? MARK[st] : ""}</text>
          </g>
        );
      })}
    </svg>
  );
}
