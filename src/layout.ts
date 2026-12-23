import { MAX_GROUP } from "./groups";

/** 화면 배치: 패널을 잎으로 하는 이진 분할 트리. 모든 함수는 새 값을 돌려준다. */
export type Dir = "row" | "col";
export type Node =
  | { type: "pane"; session: string | null }
  | { type: "split"; dir: Dir; ratio: number; first: Node; second: Node };
export type Preset = 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8;
export type Zone = "center" | "left" | "right" | "top" | "bottom";
/** `focus`는 `leaves` 순서의 패널 번호. */
export type View = { tree: Node; focus: number };
export type Rect = { x: number; y: number; w: number; h: number };
/** `path`는 뿌리에서 내려가는 길(0 = first, 1 = second). */
export type Divider = { path: string; dir: Dir; ratio: number; area: Rect };

/** 경계선을 옮기거나 나눌 때 패널마다 남기는 크기(머리글과 터미널 몇 줄). 패널 수는 이 크기로만 막는다(D153). */
export const MIN_PANE = { row: 160, col: 110 };
/** 이웃한 패널 사이의 간격(px). */
export const GAP = 6;

/** 가로 `w`·세로 `h`픽셀 패널을 `dir`로 나눠도 두 쪽이 최소 크기를 지키는지. */
export function roomFor(dir: Dir, w: number, h: number): boolean {
  // 나눈 두 패널 사이의 간격도 필요하다.
  return dir === "row" ? w >= 2 * MIN_PANE.row + GAP : h >= 2 * MIN_PANE.col + GAP;
}

/** 이웃한 쪽에만 간격의 절반씩 둔다. */
export function insets({ x, y, w, h }: Rect): { left: number; top: number; right: number; bottom: number } {
  const half = GAP / 2;
  return {
    left: x > 0 ? half : 0,
    top: y > 0 ? half : 0,
    right: x + w < 0.999999 ? half : 0,
    bottom: y + h < 0.999999 ? half : 0,
  };
}

/** 전체가 `w`×`h`픽셀일 때 `index`번째 패널의 크기. 하나를 최대화해 두었어도 나뉜 모양으로 잰다. */
export function paneSize(tree: Node, index: number, w: number, h: number): { w: number; h: number } {
  const rect = geometry(tree).panes[index];
  if (!rect) return { w: 0, h: 0 };
  const inset = insets(rect);
  return { w: rect.w * w - inset.left - inset.right, h: rect.h * h - inset.top - inset.bottom };
}

/** `session`을 `target` 패널의 가장자리에 놓아 `dir`로 나눌 자리가 있는지. 이미 보이는 세션이면 비우고 간 자리까지 넣어 잰다. */
export function dropRoom(tree: Node, session: string, target: number, dir: Dir, w: number, h: number): boolean {
  const source = leaves(tree).indexOf(session);
  if (source === target) return true; // 자기 자리에 놓으면 아무것도 바뀌지 않는다
  const rest = source < 0 ? tree : atPane(tree, source, () => null)!;
  const size = paneSize(rest, source >= 0 && source < target ? target - 1 : target, w, h);
  return roomFor(dir, size.w, size.h);
}

export const MIN_RATIO = 0.15;
export const MAX_RATIO = 1 - MIN_RATIO;

const pane = (session: string | null): Node => ({ type: "pane", session });
const join = (dir: Dir, first: Node, second: Node, ratio = 0.5): Node => ({
  type: "split",
  dir,
  ratio,
  first,
  second,
});

export function leaves(tree: Node): (string | null)[] {
  return tree.type === "pane" ? [tree.session] : [...leaves(tree.first), ...leaves(tree.second)];
}

/** `index`번째 패널을 `change`의 결과로 바꾼다. `null`이면 패널을 없애고 형제가 자리를 채운다. */
function atPane(tree: Node, index: number, change: (session: string | null) => Node | null): Node | null {
  if (tree.type === "pane") return change(tree.session);
  const left = leaves(tree.first).length;
  const inFirst = index < left;
  const child = atPane(inFirst ? tree.first : tree.second, inFirst ? index : index - left, change);
  if (child === null) return inFirst ? tree.second : tree.first;
  return inFirst ? { ...tree, first: child } : { ...tree, second: child };
}

function fill(tree: Node, sessions: (string | null)[]): Node {
  let i = 0;
  const walk = (node: Node): Node =>
    node.type === "pane"
      ? pane(sessions[i++] ?? null)
      : { ...node, first: walk(node.first), second: walk(node.second) };
  return walk(tree);
}

function template(n: Preset): Node {
  const empty = pane(null);
  if (n === 1) return empty;
  if (n === 2) return join("row", empty, empty);
  if (n === 3) return join("row", empty, join("col", empty, empty), 0.55);
  // 4개부터는 위아래 두 칸짜리 열을 왼쪽부터 채운다. 홀수면 마지막 열은 한 칸.
  const columns = (k: number, panes: number): Node => {
    const column = panes === 1 ? empty : join("col", empty, empty);
    return k === 1 ? column : join("row", join("col", empty, empty), columns(k - 1, panes - 2), 1 / k);
  };
  return columns(Math.ceil(n / 2), n);
}

export function preset(view: View, n: Preset): View {
  const current = leaves(view.tree);
  const focused = current[view.focus] ?? null;
  // 패널이 늘면 자리를 그대로 두고, 줄면 빈 패널부터 버린다.
  let sessions = current;
  if (n < current.length) {
    sessions = current.filter((s) => s !== null);
    // 보고 있던 세션은 잘려 나가지 않게 맨 앞으로 옮긴다.
    if (focused !== null && sessions.indexOf(focused) >= n) {
      sessions = [focused, ...sessions.filter((s) => s !== focused)];
    }
  }
  const tree = fill(template(n), sessions);
  const focus = focused === null ? Math.min(view.focus, n - 1) : leaves(tree).indexOf(focused);
  return { tree, focus: Math.max(0, focus) };
}

/** 묶음을 열 때의 화면: 묶인 세션(`MAX_GROUP`개까지)을 순서대로 나눈다. */
export function forSessions(sessions: string[]): View {
  const ids = sessions.slice(0, MAX_GROUP);
  const n = Math.max(1, ids.length) as Preset;
  return { tree: fill(template(n), ids), focus: 0 };
}

/** 묶이지 않은 세션을 열 때의 화면: 칸 하나. */
export function single(session: string): View {
  return { tree: pane(session), focus: 0 };
}

/** 비율만 다르거나 좌우·상하를 통째로 바꾼 모양이면 그 레이아웃으로 본다. */
export function presetOf(tree: Node): Preset | null {
  const shape = (node: Node): string =>
    node.type === "pane" ? "p" : `${node.dir}(${shape(node.first)}${shape(node.second)})`;
  const now = shape(tree);
  const same = (n: Preset) => [template(n), transpose(template(n))].some((t) => shape(t) === now);
  return ([1, 2, 3, 4, 5, 6, 7, 8] as const).find(same) ?? null;
}

/** 이미 보이면 그 패널로, 아니면 초점 패널(비었을 때) → 빈 패널 → 초점 패널 교체 순서로 연다. */
export function show(view: View, session: string): View {
  const current = leaves(view.tree);
  const visible = current.indexOf(session);
  if (visible >= 0) return { tree: view.tree, focus: visible };
  const empty = current.indexOf(null);
  const focus = current[view.focus] === null || empty < 0 ? view.focus : empty;
  return { tree: atPane(view.tree, focus, () => pane(session))!, focus };
}

/** 목록에서 세션을 골랐을 때의 화면: 빈 칸을 만들어 두었으면 그 칸을 채우고, 아니면 그 세션만 보여 준다. */
export function pick(view: View, session: string): View {
  return leaves(view.tree).includes(null) ? show(view, session) : single(session);
}

/** 초점 패널 옆에 빈 패널을 더하고 그리로 간다. 자리가 있는지는 부르는 쪽이 `paneSize`와 `roomFor`로 본다. */
export function split(view: View, dir: Dir): View {
  const tree = atPane(view.tree, view.focus, (s) => join(dir, pane(s), pane(null)))!;
  return { tree, focus: view.focus + 1 };
}

/** 패널을 없애고 이웃이 자리를 채운다(세션은 그대로 돈다). 마지막 한 칸은 비우기만 한다. */
export function closePane(view: View, index = view.focus): View {
  const current = leaves(view.tree);
  if (index < 0 || index >= current.length) return view;
  if (current.length === 1) return current[0] === null ? view : { tree: pane(null), focus: 0 };
  const tree = atPane(view.tree, index, () => null)!;
  if (index !== view.focus) return { tree, focus: view.focus > index ? view.focus - 1 : view.focus };
  // 닫은 자리의 가운데를 이제 차지한 패널이 이웃이다.
  const old = geometry(view.tree).panes[index];
  const [cx, cy] = [old.x + old.w / 2, old.y + old.h / 2];
  const next = geometry(tree).panes.findIndex((r) => cx >= r.x && cx < r.x + r.w && cy >= r.y && cy < r.y + r.h);
  return { tree, focus: next >= 0 ? next : Math.min(index, current.length - 2) };
}

/** 놓았을 때 실제로 적용할 위치. 빈 패널은 어디에 놓아도 채운다. */
export function dropZone(tree: Node, target: number, zone: Zone): Zone {
  return leaves(tree)[target] === null ? "center" : zone;
}

export function drop(view: View, session: string, target: number, zone: Zone): View | null {
  const current = leaves(view.tree);
  const source = current.indexOf(session);
  const where = dropZone(view.tree, target, zone);
  if (where === "center") {
    // 이미 보이던 세션이면 대상에 있던 것과 자리를 바꾼다.
    const next = [...current];
    if (source >= 0) next[source] = current[target];
    next[target] = session;
    return { tree: fill(view.tree, next), focus: target };
  }
  if (source === target) return null;
  let tree = view.tree;
  let at = target;
  if (source >= 0) {
    tree = atPane(tree, source, () => null)!;
    if (source < at) at -= 1;
  }
  const before = where === "left" || where === "top";
  const dir: Dir = where === "left" || where === "right" ? "row" : "col";
  tree = atPane(tree, at, (s) =>
    before ? join(dir, pane(session), pane(s)) : join(dir, pane(s), pane(session)),
  )!;
  return { tree, focus: before ? at : at + 1 };
}

export function resize(tree: Node, path: string, ratio: number): Node {
  if (tree.type === "pane") return tree;
  if (path === "") {
    // 저장했다가 읽어도 같은 값이 되도록 자릿수를 줄인다.
    const short = Math.round(ratio * 1e4) / 1e4;
    return { ...tree, ratio: Math.min(MAX_RATIO, Math.max(MIN_RATIO, short)) };
  }
  const rest = path.slice(1);
  return path[0] === "0"
    ? { ...tree, first: resize(tree.first, rest, ratio) }
    : { ...tree, second: resize(tree.second, rest, ratio) };
}

/** 안의 모든 패널이 `min` 픽셀을 지키는 데 필요한 길이. */
function need(node: Node, dir: Dir, min: number): number {
  if (node.type === "pane") return min;
  const first = need(node.first, dir, min);
  const second = need(node.second, dir, min);
  return node.dir === dir
    ? Math.max(first / node.ratio, second / (1 - node.ratio))
    : Math.max(first, second);
}

/** `path`의 경계선이 갈 수 있는 비율. `size`는 그 경계선이 나누는 영역의 길이(픽셀). */
export function ratioRange(tree: Node, path: string, size: number, min: number): [number, number] {
  if (tree.type === "pane") return [MIN_RATIO, MAX_RATIO];
  if (path !== "") {
    const child = path[0] === "0" ? tree.first : tree.second;
    return ratioRange(child, path.slice(1), size, min);
  }
  const low = Math.max(MIN_RATIO, need(tree.first, tree.dir, min) / size);
  const high = Math.min(MAX_RATIO, 1 - need(tree.second, tree.dir, min) / size);
  // 창이 작아 이미 좁으면 지금보다 더 좁히지만 않는다.
  return [Math.min(low, tree.ratio), Math.max(high, tree.ratio)];
}

/** 같은 방향으로 이어진 칸들을 순서대로 한 줄에 편다. */
const inLine = (node: Node, dir: Dir): Node[] =>
  node.type === "split" && node.dir === dir ? [...inLine(node.first, dir), ...inLine(node.second, dir)] : [node];

/** 한 줄의 칸을 똑같은 크기로 다시 엮는다. 가운데서 나눠 비율이 한계(`MIN_RATIO`) 안에 머문다. */
const evenly = (dir: Dir, parts: Node[]): Node => {
  if (parts.length === 1) return parts[0];
  const half = Math.floor(parts.length / 2);
  return join(dir, evenly(dir, parts.slice(0, half)), evenly(dir, parts.slice(half)), Math.round((half / parts.length) * 1e4) / 1e4);
};

/** 나란히 놓인 칸을 모두 같은 크기로 맞춘다. 칸의 순서는 그대로다. */
export function equalize(tree: Node): Node {
  if (tree.type === "pane") return tree;
  return evenly(tree.dir, inLine(tree, tree.dir).map(equalize));
}

export function transpose(tree: Node): Node {
  if (tree.type === "pane") return tree;
  return join(tree.dir === "row" ? "col" : "row", transpose(tree.first), transpose(tree.second), tree.ratio);
}

/** 지운 세션과 두 번 나오는 세션은 빈 패널로 바꾼다. */
export function prune(tree: Node, ids: string[]): Node {
  const left = new Set(ids);
  return fill(
    tree,
    leaves(tree).map((s) => (s !== null && left.delete(s) ? s : null)),
  );
}

export function geometry(tree: Node): { panes: Rect[]; dividers: Divider[] } {
  const panes: Rect[] = [];
  const dividers: Divider[] = [];
  // 0.4처럼 나눈 값의 오차를 없앤다.
  const round = (v: number) => Math.round(v * 1e6) / 1e6;
  const walk = (node: Node, area: Rect, path: string) => {
    if (node.type === "pane") {
      panes.push(area);
      return;
    }
    dividers.push({ path, dir: node.dir, ratio: node.ratio, area });
    const { x, y, w, h } = area;
    if (node.dir === "row") {
      const first = round(w * node.ratio);
      walk(node.first, { x, y, w: first, h }, `${path}0`);
      walk(node.second, { x: round(x + first), y, w: round(w - first), h }, `${path}1`);
    } else {
      const first = round(h * node.ratio);
      walk(node.first, { x, y, w, h: first }, `${path}0`);
      walk(node.second, { x, y: round(y + first), w, h: round(h - first) }, `${path}1`);
    }
  };
  walk(tree, { x: 0, y: 0, w: 1, h: 1 }, "");
  return { panes, dividers };
}

/** 패널 안의 상대 좌표(0~1). 가운데 절반은 "center", 바깥은 가장 가까운 변. */
export function zoneAt(x: number, y: number): Zone {
  if (x > 0.25 && x < 0.75 && y > 0.25 && y < 0.75) return "center";
  const edges: [Zone, number][] = [
    ["left", x],
    ["right", 1 - x],
    ["top", y],
    ["bottom", 1 - y],
  ];
  return edges.reduce((best, edge) => (edge[1] < best[1] ? edge : best))[0];
}
