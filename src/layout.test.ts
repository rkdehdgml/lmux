import { describe, expect, it } from "vitest";
import {
  closePane,
  drop,
  dropRoom,
  dropZone,
  equalize,
  forSessions,
  geometry,
  leaves,
  MAX_RATIO,
  MIN_RATIO,
  type Node,
  paneSize,
  pick,
  preset,
  presetOf,
  prune,
  ratioRange,
  resize,
  roomFor,
  show,
  single,
  split,
  transpose,
  type View,
  zoneAt,
} from "./layout";

const pane = (session: string | null): Node => ({ type: "pane", session });
const row = (first: Node, second: Node, ratio = 0.5): Node => ({
  type: "split",
  dir: "row",
  ratio,
  first,
  second,
});
const col = (first: Node, second: Node, ratio = 0.5): Node => ({
  type: "split",
  dir: "col",
  ratio,
  first,
  second,
});
const view = (tree: Node, focus = 0): View => ({ tree, focus });

describe("preset", () => {
  it("builds the four layouts and recognizes them", () => {
    for (const n of [1, 2, 3, 4] as const) {
      const next = preset(view(pane("a")), n);
      expect(leaves(next.tree)).toHaveLength(n);
      expect(leaves(next.tree)[0]).toBe("a");
      expect(presetOf(next.tree)).toBe(n);
    }
  });

  it("keeps the focused session when panes are reduced", () => {
    const four = view(row(col(pane("a"), pane("b")), col(pane("c"), pane("d"))), 3);
    const one = preset(four, 1);
    expect(leaves(one.tree)).toEqual(["d"]);
    const two = preset(four, 2);
    expect(leaves(two.tree)).toEqual(["d", "a"]);
    expect(two.focus).toBe(0);
  });

  it("keeps the order and focus when panes are added", () => {
    const next = preset(view(row(pane("a"), pane("b")), 1), 4);
    expect(leaves(next.tree)).toEqual(["a", "b", null, null]);
    expect(next.focus).toBe(1);
  });

  it("is still recognized after resizing but not after other changes", () => {
    expect(presetOf(row(pane("a"), pane("b"), 0.7))).toBe(2);
    expect(presetOf(col(pane("a"), pane("b")))).toBe(2);
    expect(presetOf(row(row(pane("a"), pane("b")), pane("c")))).toBeNull();
  });

  it("tells apart layouts with the same tree shape but other directions", () => {
    const two = row(pane("a"), pane("b"));
    expect(presetOf(row(two, two))).toBeNull();
    expect(presetOf(row(pane("a"), two))).toBeNull();
    expect(presetOf(col(pane("a"), two))).toBe(3);
    expect(presetOf(col(two, two))).toBe(4);
  });
});

describe("show", () => {
  it("focuses a session that is already visible", () => {
    const start = view(row(pane("a"), pane("b")));
    expect(show(start, "b")).toEqual({ tree: start.tree, focus: 1 });
  });

  it("fills the focused pane if empty, then any empty pane, then replaces", () => {
    expect(show(view(row(pane(null), pane(null)), 1), "a")).toEqual(
      view(row(pane(null), pane("a")), 1),
    );
    expect(show(view(row(pane("a"), pane(null))), "b")).toEqual(
      view(row(pane("a"), pane("b")), 1),
    );
    expect(show(view(row(pane("a"), pane("b")), 1), "c")).toEqual(
      view(row(pane("a"), pane("c")), 1),
    );
  });
});

describe("split", () => {
  it("adds an empty pane beside or below the focused one and focuses it", () => {
    expect(split(view(pane("a")), "row")).toEqual(view(row(pane("a"), pane(null)), 1));
    expect(split(view(row(pane("a"), pane("b"))), "col")).toEqual(
      view(row(col(pane("a"), pane(null)), pane("b")), 1),
    );
  });

  it("개수로는 막지 않는다(크기는 paneSize와 roomFor가 본다)", () => {
    let now = view(pane("a"));
    for (let i = 0; i < 20; i++) now = split(now, i % 2 ? "col" : "row");
    expect(leaves(now.tree)).toHaveLength(21);
    expect(now.focus).toBe(20);
    expect(presetOf(now.tree)).toBeNull();
  });
});

describe("closePane", () => {
  const four = row(col(pane("a"), pane("b")), col(pane("c"), pane("d")));

  it("칸을 없애고, 그 자리를 채운 이웃으로 초점을 옮긴다", () => {
    expect(closePane(view(four, 1))).toEqual(view(row(pane("a"), col(pane("c"), pane("d"))), 0));
    expect(closePane(view(four, 0))).toEqual(view(row(pane("b"), col(pane("c"), pane("d"))), 0));
    expect(closePane(view(four, 3))).toEqual(view(row(col(pane("a"), pane("b")), pane("c")), 2));
  });

  it("초점이 아닌 칸을 닫으면 보던 칸에 초점이 남는다", () => {
    expect(closePane(view(four, 3), 0)).toEqual(view(row(pane("b"), col(pane("c"), pane("d"))), 2));
    expect(closePane(view(four, 0), 3)).toEqual(view(row(col(pane("a"), pane("b")), pane("c")), 0));
  });

  it("빈 칸도 닫고, 마지막 한 칸은 비우기만 한다", () => {
    expect(closePane(view(row(pane("a"), pane(null)), 1))).toEqual(view(pane("a")));
    expect(closePane(view(pane("a")))).toEqual(view(pane(null)));
    const empty = view(pane(null));
    expect(closePane(empty)).toBe(empty); // 바뀐 것이 없으면 다시 저장하지 않는다
    expect(closePane(view(four), 9)).toEqual(view(four));
  });
});

describe("칸 크기", () => {
  const two = row(pane("a"), pane("b"));

  it("나뉜 모양과 화면 크기로 재고, 이웃 쪽 간격 절반씩을 뺀다", () => {
    expect(paneSize(pane("a"), 0, 800, 600)).toEqual({ w: 800, h: 600 });
    expect(paneSize(two, 0, 800, 600)).toEqual({ w: 397, h: 600 });
    expect(paneSize(row(pane("a"), col(pane("b"), pane("c"))), 2, 800, 600)).toEqual({ w: 397, h: 297 });
  });

  it("끌어 놓을 때는 옮기는 세션이 비운 자리까지 넣어 잰다", () => {
    // 600px를 반씩 쓰는 두 칸(295px)은 더 못 나누지만, 옆 칸을 옮겨 오면 600px를 다시 나눈다.
    expect(dropRoom(two, "z", 1, "row", 600, 400)).toBe(false);
    expect(dropRoom(two, "a", 1, "row", 600, 400)).toBe(true);
    expect(dropRoom(two, "a", 1, "col", 600, 200)).toBe(false);
  });
});

describe("drop", () => {
  it("splits on an edge and puts the session on that side", () => {
    expect(drop(view(pane("a")), "b", 0, "left")).toEqual(view(row(pane("b"), pane("a"))));
    expect(drop(view(pane("a")), "b", 0, "bottom")).toEqual(view(col(pane("a"), pane("b")), 1));
  });

  it("moves a visible session instead of showing it twice", () => {
    const start = view(row(pane("a"), col(pane("b"), pane("c"))));
    expect(drop(start, "a", 2, "right")).toEqual(
      view(col(pane("b"), row(pane("c"), pane("a"))), 2),
    );
  });

  it("swaps on the center and fills an empty pane from any zone", () => {
    expect(drop(view(row(pane("a"), pane("b"))), "a", 1, "center")).toEqual(
      view(row(pane("b"), pane("a")), 1),
    );
    expect(drop(view(row(pane("a"), pane(null))), "c", 1, "left")).toEqual(
      view(row(pane("a"), pane("c")), 1),
    );
  });

  it("does nothing when a session is dropped on its own edge", () => {
    expect(drop(view(row(pane("a"), pane("b"))), "a", 0, "left")).toBeNull();
  });

  it("칸이 여덟 개여도 가장자리에 놓으면 나누고, 빈 칸은 어디에 놓아도 채운다", () => {
    const full = preset(view(pane("a")), 8).tree;
    expect(dropZone(full, 0, "left")).toBe("left");
    expect(dropZone(full, 7, "left")).toBe("center");
    expect(leaves(drop(view(full), "z", 0, "left")!.tree)).toHaveLength(9);
    const filled = row(col(pane("a"), pane("b")), col(pane("c"), pane("d")));
    expect(leaves(drop(view(filled), "d", 0, "left")!.tree)).toEqual(["d", "a", "b", "c"]);
  });
});

describe("resize, transpose, prune", () => {
  it("changes one split by path and clamps the ratio", () => {
    const start = row(pane("a"), col(pane("b"), pane("c")));
    expect(resize(start, "1", 0.99)).toEqual(row(pane("a"), col(pane("b"), pane("c"), 0.85)));
    expect(resize(start, "", 0)).toEqual(row(pane("a"), col(pane("b"), pane("c")), 0.15));
  });

  it("keeps ratios short so that saved layouts compare equal", () => {
    expect(resize(row(pane("a"), pane("b")), "", 0.4234567891)).toEqual(
      row(pane("a"), pane("b"), 0.4235),
    );
  });

  it("limits a divider so that every pane keeps a minimum size", () => {
    expect(ratioRange(row(pane("a"), col(pane("b"), pane("c"))), "", 1000, 160)).toEqual([
      0.16, 0.84,
    ]);
    // 안쪽에서 다시 나눈 쪽은 그만큼 더 커야 한다.
    const [low, high] = ratioRange(col(col(pane("a"), pane("b")), pane("c")), "", 600, 110);
    expect(low).toBeCloseTo(220 / 600);
    expect(high).toBeCloseTo(1 - 110 / 600);
    // 이미 좁으면 지금보다 더 좁히지만 않는다.
    expect(ratioRange(row(pane("a"), pane("b"), 0.3), "", 200, 160)).toEqual([0.3, 0.3]);
  });

  it("splits only a pane that is big enough for two", () => {
    expect(roomFor("row", 326, 50)).toBe(true);
    expect(roomFor("row", 325, 900)).toBe(false);
    expect(roomFor("col", 50, 226)).toBe(true);
    expect(roomFor("col", 900, 225)).toBe(false);
  });

  it("makes the panes next to each other the same size", () => {
    const start = row(pane("a"), col(pane("b"), pane("c"), 0.2), 0.7);
    expect(equalize(start)).toEqual(row(pane("a"), col(pane("b"), pane("c"))));
    expect(equalize(pane("a"))).toEqual(pane("a"));
  });

  it("gives panes in one line the same size, however they were split", () => {
    const line = row(pane("a"), row(pane("b"), row(pane("c"), pane("d"))));
    for (const tree of [line, col(pane("top"), line)]) {
      const widths = geometry(equalize(tree)).panes.slice(-4).map((p) => p.w);
      for (const w of widths) expect(w).toBeCloseTo(0.25, 3);
    }
    const nine = [..."bcdefghi"].reduce<Node>((all, id) => row(all, pane(id)), pane("a"));
    const even = equalize(nine);
    expect(leaves(even)).toEqual([..."abcdefghi"]);
    for (const p of geometry(even).panes) expect(p.w).toBeCloseTo(1 / 9, 3);
    for (const d of geometry(even).dividers) expect(d.ratio >= MIN_RATIO && d.ratio <= MAX_RATIO).toBe(true);
  });

  it("flips every direction", () => {
    expect(transpose(row(pane("a"), col(pane("b"), pane("c"))))).toEqual(
      col(pane("a"), row(pane("b"), pane("c"))),
    );
  });

  it("empties panes of missing or repeated sessions", () => {
    expect(prune(row(pane("gone"), col(pane("a"), pane("a"))), ["a"])).toEqual(
      row(pane(null), col(pane("a"), pane(null))),
    );
  });
});

describe("geometry", () => {
  it("gives each pane and divider its area", () => {
    const { panes, dividers } = geometry(row(pane("a"), col(pane("b"), pane("c")), 0.6));
    expect(panes).toEqual([
      { x: 0, y: 0, w: 0.6, h: 1 },
      { x: 0.6, y: 0, w: 0.4, h: 0.5 },
      { x: 0.6, y: 0.5, w: 0.4, h: 0.5 },
    ]);
    expect(dividers).toEqual([
      { path: "", dir: "row", ratio: 0.6, area: { x: 0, y: 0, w: 1, h: 1 } },
      { path: "1", dir: "col", ratio: 0.5, area: { x: 0.6, y: 0, w: 0.4, h: 1 } },
    ]);
  });

  it("picks the zone under the pointer", () => {
    expect(zoneAt(0.5, 0.5)).toBe("center");
    expect(zoneAt(0.05, 0.5)).toBe("left");
    expect(zoneAt(0.95, 0.6)).toBe("right");
    expect(zoneAt(0.5, 0.02)).toBe("top");
    expect(zoneAt(0.6, 0.98)).toBe("bottom");
  });
});

describe("묶음 열기", () => {
  it("묶인 세션을 순서대로 1~8칸에 나눈다", () => {
    for (const ids of [["a"], ["a", "b"], ["a", "b", "c"], ["a", "b", "c", "d"], [..."abcde"], [..."abcdef"], [..."abcdefg"], [..."abcdefgh"]]) {
      const view = forSessions(ids);
      expect(leaves(view.tree)).toEqual(ids);
      expect(presetOf(view.tree)).toBe(ids.length);
      expect(view.focus).toBe(0);
    }
  });
  it("묶이지 않은 세션은 칸 하나", () => {
    const view = single("a");
    expect(leaves(view.tree)).toEqual(["a"]);
    expect(view.focus).toBe(0);
  });
  it("목록에서 고르면 비워 둔 칸을 채우고, 빈 칸이 없으면 그 세션만 보인다", () => {
    const two = pick(split(single("a"), "row"), "b");
    expect(leaves(two.tree)).toEqual(["a", "b"]);
    expect(two.focus).toBe(1);
    expect(leaves(pick(two, "c").tree)).toEqual(["c"]);
    // 이미 보이는 세션을 고르면 빈 칸은 그대로 두고 그 칸으로 간다
    const same = pick(split(single("a"), "row"), "a");
    expect(leaves(same.tree)).toEqual(["a", null]);
    expect(same.focus).toBe(0);
  });
  it("5~8칸은 열 너비가 같고 홀수면 마지막 열만 한 칸이다", () => {
    for (const n of [5, 6, 7, 8]) {
      const { panes } = geometry(forSessions([..."abcdefgh"].slice(0, n)).tree);
      const cols = Math.ceil(n / 2);
      expect(panes.every((p) => Math.abs(p.w - panes[0].w) < 1e-5)).toBe(true);
      expect(new Set(panes.map((p) => p.x.toFixed(4))).size).toBe(cols);
      expect(panes.filter((p) => p.h === panes[0].h * 2)).toHaveLength(n % 2);
    }
  });
  it("8개를 넘기면 앞의 8개만 쓴다", () => {
    expect(leaves(forSessions([..."abcdefghi"]).tree)).toEqual([..."abcdefgh"]);
  });
});
