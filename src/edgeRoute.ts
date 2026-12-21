export type Point = { x: number; y: number };
export type Rect = { x: number; y: number; w: number; h: number };
type Seg = [Point, Point, Point, Point]; // 3차 베지어: 시작, 제어1, 제어2, 끝
export type Route = { d: string; pts: Point[] };
export type RouteOpts = { margin?: number; free?: boolean };

const P = (x: number, y: number): Point => ({ x, y });
const bez = (s: Seg, t: number): Point => {
  const u = 1 - t, a = u * u * u, b = 3 * u * u * t, c = 3 * u * t * t, d = t * t * t;
  return P(a * s[0].x + b * s[1].x + c * s[2].x + d * s[3].x, a * s[0].y + b * s[1].y + c * s[2].y + d * s[3].y);
};
const sample = (segs: Seg[], n = 12): Point[] => segs.flatMap((s) => Array.from({ length: n + 1 }, (_, i) => bez(s, i / n)));
const toD = (segs: Seg[]) => `M${segs[0][0].x} ${segs[0][0].y}` + segs.map((s) => ` C${s[1].x} ${s[1].y},${s[2].x} ${s[2].y},${s[3].x} ${s[3].y}`).join("");

/** 기본 곡선: 아래로 나가 위에서 들어오는 S자. 되돌아 올라가면 옆으로 크게 휘는 고리, free(포인터)이고 옆이 더 멀면 가로 S자. */
export function baseCurve(a: Point, b: Point, free = false): Seg {
  const dx = b.x - a.x, dy = b.y - a.y;
  if (free && Math.abs(dx) > Math.abs(dy) * 1.5 + 40) {
    const h = dx / 2;
    return [a, P(a.x + h, a.y), P(b.x - h, b.y), b];
  }
  if (dy >= 30) {
    const m = Math.max(30, dy / 2);
    return [a, P(a.x, a.y + m), P(b.x, b.y - m), b];
  }
  // 위로 되돌아가는 경우: 바깥(오른쪽, 이미 왼쪽이 더 멀면 왼쪽)으로 휜다
  const side = dx < -40 ? -1 : 1, bulge = side * (Math.abs(dx) / 2 + 80), k = 50 + Math.max(0, -dy) / 3;
  return [a, P(a.x + bulge, a.y + k), P(b.x + bulge, b.y - k), b];
}

// Catmull-Rom 점열 → 이어진 3차 베지어
function through(pts: Point[]): Seg[] {
  const g = (i: number) => pts[Math.min(pts.length - 1, Math.max(0, i))];
  return pts.slice(0, -1).map((_, i) => {
    const p0 = g(i - 1), p1 = g(i), p2 = g(i + 1), p3 = g(i + 2);
    return [p1, P(p1.x + (p2.x - p0.x) / 6, p1.y + (p2.y - p0.y) / 6), P(p2.x - (p3.x - p1.x) / 6, p2.y - (p3.y - p1.y) / 6), p2] as Seg;
  });
}

/**
 * from→to 곡선. 표본 점이 장애물(여백 확장)과 겹치면 겹친 장애물 묶음의 좌/우 바깥 경유점(1~2개)을 지나는 곡선을 시도.
 * ponytail: 최적 경로가 아니다. 겹친 장애물의 묶음 바깥 상자만 보고 후보 4개만 시험하며, 모두 실패하면 기본 곡선을 쓴다.
 * 더 낫게 하려면 가시성 그래프+A*로 바꾼다.
 */
export function routeEdge(from: Point, to: Point, obstacles: Rect[], opts: RouteOpts = {}): Route {
  const m = opts.margin ?? 12;
  const grown = obstacles.map((o) => ({ x: o.x - m, y: o.y - m, w: o.w + 2 * m, h: o.h + 2 * m }));
  const hits = (pts: Point[], rs: Rect[]) => rs.filter((r) => pts.some((p) => p.x > r.x && p.x < r.x + r.w && p.y > r.y && p.y < r.y + r.h));
  const base = [baseCurve(from, to, opts.free)];
  const bp = sample(base);
  const bad = hits(bp, grown);
  if (!bad.length) return { d: toD(base), pts: bp };
  const x0 = Math.min(...bad.map((r) => r.x)), x1 = Math.max(...bad.map((r) => r.x + r.w));
  const y0 = Math.min(...bad.map((r) => r.y)), y1 = Math.max(...bad.map((r) => r.y + r.h));
  const cy = (y0 + y1) / 2, mid = (from.x + to.x) / 2;
  const sides = (Math.abs(mid - x0) <= Math.abs(mid - x1) ? [x0 - 8, x1 + 8] : [x1 + 8, x0 - 8]);
  for (const sx of sides) {
    for (const wps of [[P(sx, cy)], [P(sx, y0 - 8), P(sx, y1 + 8)]]) {
      const segs = through([from, ...wps, to]);
      const pts = sample(segs);
      if (!hits(pts, grown).length) return { d: toD(segs), pts };
    }
  }
  return { d: toD(base), pts: bp };
}
