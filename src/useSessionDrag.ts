import { type PointerEvent as ReactPointerEvent, useRef, useState } from "react";
import type { Hit } from "./groups";
import { dropZone, leaves, type Node, type Zone, zoneAt } from "./layout";

export type DropTarget = { pane: number; zone: Zone };
/** `target`은 패널 위, `side`는 사이드바 위(묶기)에 놓을 자리다. 둘 중 하나만 있다. */
export type DragState = { session: string; target?: DropTarget; side?: Hit; x: number; y: number };

/**
 * 화면 좌표 아래의 사이드바 놓을 자리. 요소의 `data-*` 표식을 읽는다.
 * 묶음 안 칸은 위·아래(좌우로 나란한 칸은 왼쪽·오른쪽) 절반으로 앞·뒤를 가르고, 묶음 카드의 나머지는 "묶음에 넣기"다.
 */
export function hitAt(x: number, y: number): Hit | undefined {
  const el = document.elementFromPoint(x, y);
  if (!el) return;
  const member = el.closest<HTMLElement>("[data-member]");
  if (member) {
    const box = member.getBoundingClientRect();
    const after = member.dataset.axis === "x" ? x >= box.left + box.width / 2 : y >= box.top + box.height / 2;
    return { kind: "member", group: member.dataset.group!, id: member.dataset.member!, after };
  }
  const group = el.closest<HTMLElement>("[data-group]");
  if (group) return { kind: "group", group: group.dataset.group! };
  const sess = el.closest<HTMLElement>("[data-sess]");
  if (sess) return { kind: "session", id: sess.dataset.sess! };
  // 머리글의 단추(추가·이름 바꾸기 등)와 입력칸 위는 "빼기"가 아니다. 접기·펴기를 맡은 이름 줄은 머리글 자체로 본다.
  if (el.closest("button:not(.project-toggle), input")) return;
  const free = el.closest<HTMLElement>("[data-free]");
  if (free) return { kind: "free", project: free.dataset.free! };
  // 사이드바의 나머지 빈 곳(프로젝트 사이, 아래 여백, 안내 문구)에 놓아도 묶음에서 빠진다.
  if (el.closest(".sidebar")) return { kind: "free" };
}

/** 이만큼 움직여야 클릭이 아니라 끌기로 본다. */
const THRESHOLD = 6;

/** 끌기가 끝난 뒤 같은 요소에서 클릭이 이어서 실행되지 않게 한다. */
function swallowClick() {
  const stop = (e: Event) => {
    e.preventDefault();
    e.stopPropagation();
  };
  window.addEventListener("click", stop, true);
  setTimeout(() => window.removeEventListener("click", stop, true));
}

/**
 * 세션을 패널로 끌어다 놓는다. HTML 끌어다 놓기 대신 포인터 이벤트를 써서 Tauri의 파일 끌기 설정과
 * 터미널의 끌기 처리에 기대지 않는다. Esc나 창 전환으로 취소한다.
 */
export function useSessionDrag(
  tree: Node,
  onDrop: (session: string, target: DropTarget) => void,
  /** 끌었지만 아무것도 바꾸지 않고 끝났을 때. */
  onCancel: () => void,
  /** 사이드바의 세션·묶음 위에 놓았을 때(묶기). */
  onDropSide?: (session: string, hit: Hit) => void,
) {
  const [drag, setDrag] = useState<DragState>();
  // 끄는 동안 등록한 함수가 최신 값을 보게 한다.
  const latest = useRef({ tree, onDrop, onCancel, onDropSide });
  latest.current = { tree, onDrop, onCancel, onDropSide };

  const begin = (session: string) => (down: ReactPointerEvent) => {
    // 머리글 안의 단추는 끌기 손잡이가 아니다.
    const button = (down.target as Element).closest("button");
    if (down.button !== 0 || (button && button !== down.currentTarget)) return;
    let moving = false;
    let cancelled = false;

    const find = (x: number, y: number): DropTarget | undefined => {
      const el = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-pane]");
      if (!el) return;
      const pane = Number(el.dataset.pane);
      const now = latest.current.tree;
      // 자기 자리에 놓으면 아무것도 바뀌지 않는다.
      if (leaves(now)[pane] === session) return;
      const box = el.getBoundingClientRect();
      const zone = zoneAt((x - box.left) / box.width, (y - box.top) / box.height);
      return { pane, zone: dropZone(now, session, pane, zone) };
    };
    const move = (e: PointerEvent) => {
      if (e.pointerId !== down.pointerId) return;
      // 놓기 알림을 못 받은 경우.
      if (e.buttons === 0) {
        cancel();
        return end();
      }
      if (cancelled) return;
      if (!moving && Math.hypot(e.clientX - down.clientX, e.clientY - down.clientY) < THRESHOLD) {
        return;
      }
      moving = true;
      document.body.classList.add("dragging");
      const target = find(e.clientX, e.clientY);
      setDrag({ session, target, side: target ? undefined : hitAt(e.clientX, e.clientY), x: e.clientX, y: e.clientY });
    };
    const up = (e: PointerEvent) => {
      if (e.pointerId !== down.pointerId) return;
      // 놓은 자리는 `end()`가 body의 dragging 표시를 지우기 전에 판정한다(끄는 동안 숨겨 둔 단추가 되살아나 가리지 않게).
      const at = moving && !cancelled ? find(e.clientX, e.clientY) : undefined;
      const side = moving && !cancelled && !at ? hitAt(e.clientX, e.clientY) : undefined;
      end();
      if (!moving) return;
      // 끌었다면 놓으면서 생기는 클릭은 버린다.
      swallowClick();
      if (cancelled) return;
      if (at) return latest.current.onDrop(session, at);
      if (side && latest.current.onDropSide) latest.current.onDropSide(session, side);
      else latest.current.onCancel();
    };
    // 단추를 놓을 때까지 지켜본다. 그래야 뒤따르는 클릭을 버릴 수 있다.
    const cancel = () => {
      if (!moving) return end();
      if (cancelled) return;
      cancelled = true;
      document.body.classList.remove("dragging");
      setDrag(undefined);
      latest.current.onCancel();
    };
    const lost = (e: PointerEvent) => {
      if (e.pointerId !== down.pointerId) return;
      cancel();
      end();
    };
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || !moving || cancelled) return;
      e.preventDefault();
      e.stopPropagation();
      cancel();
    };
    const end = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", lost);
      window.removeEventListener("blur", cancel);
      window.removeEventListener("keydown", key, true);
      document.body.classList.remove("dragging");
      setDrag(undefined);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", lost);
    window.addEventListener("blur", cancel);
    window.addEventListener("keydown", key, true);
  };

  return { drag, begin };
}
