import { type KeyboardEvent as ReactKeyboardEvent, useEffect, useRef, useState } from "react";
import type { SavedLayout } from "./api";
import { Dialog } from "./Dialog";
import { AddPaneIcon, LayoutIcon, SwapIcon } from "./icons";
import { type Dir, leaves, type Node, type Preset, presetOf } from "./layout";

const PRESETS: { n: 1 | 2 | 3 | 4; button: string; text: string }[] = [
  { n: 1, button: "1개", text: "1개 · 집중 모드" },
  { n: 2, button: "2개", text: "2개" },
  { n: 3, button: "3개", text: "1 + 2" },
  { n: 4, button: "4개", text: "2 × 2" },
];

const DIRS: { dir: Dir; text: string; keys: string }[] = [
  { dir: "row", text: "오른쪽에 추가", keys: "Ctrl+\\" },
  { dir: "col", text: "아래에 추가", keys: "Ctrl+Shift+\\" },
];

/** `＋`: 지금 보는 패널 옆에 빈 패널을 더한다. 개수가 아니라 자리로만 막으므로, 열 때마다 자리를 잰다. */
function AddPane({ canSplit, onSplit, shortcuts }: Pick<Props, "canSplit" | "onSplit" | "shortcuts">) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const items = () => [...(root.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])];
  useEffect(() => {
    if (!open) return;
    items()[0]?.focus();
    const down = (e: PointerEvent) => {
      if (!(e.target instanceof globalThis.Node) || !root.current?.contains(e.target)) setOpen(false);
    };
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || document.querySelector("dialog[open]")) return;
      e.preventDefault();
      e.stopPropagation(); // 에이전트를 중단시키는 Esc로 새지 않게 한다
      setOpen(false);
      button.current?.focus();
    };
    const shut = () => setOpen(false);
    window.addEventListener("pointerdown", down, true);
    window.addEventListener("keydown", key, true);
    window.addEventListener("resize", shut); // 자리가 달라진다
    return () => {
      window.removeEventListener("pointerdown", down, true);
      window.removeEventListener("keydown", key, true);
      window.removeEventListener("resize", shut);
    };
  }, [open]);
  const move = (e: ReactKeyboardEvent) => {
    if (e.key === "Tab") return setOpen(false);
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const all = items();
    const at = all.indexOf(document.activeElement as HTMLElement);
    all[(at + (e.key === "ArrowDown" ? 1 : -1) + all.length) % all.length]?.focus();
  };
  return (
    <div className="add-pane" ref={root}>
      <button
        ref={button}
        type="button"
        className={`btn ghost${open ? " pressed" : ""}`}
        aria-label="패널 추가"
        aria-haspopup="menu"
        aria-expanded={open}
        title="패널 추가"
        onClick={() => setOpen((o) => !o)}
      >
        <span className="add-plus">＋</span>
        <span className="add-caret">▾</span>
      </button>
      {open && (
        <div className="add-menu" role="menu" aria-label="패널 추가" onKeyDown={move}>
          {DIRS.map(({ dir, text, keys }) => {
            const room = canSplit(dir);
            return (
              <button
                key={dir}
                type="button"
                role="menuitem"
                tabIndex={-1}
                aria-disabled={!room}
                onClick={() => {
                  if (!room) return;
                  setOpen(false);
                  onSplit(dir);
                }}
              >
                <AddPaneIcon dir={dir} />
                <span>
                  {text}
                  {!room && <em>더 나눌 자리가 없어요</em>}
                </span>
                {shortcuts && <kbd>{keys}</kbd>}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}

type Props = {
  tree: Node;
  maximized: boolean;
  saved: SavedLayout[];
  onPreset: (n: Preset) => void;
  onTranspose: () => void;
  onOpenSaved: () => void;
  /** 지금 보는 패널을 그 방향으로 나눌 자리가 있는지. */
  canSplit: (dir: Dir) => boolean;
  onSplit: (dir: Dir) => void;
  /** 나누기 단축키가 되는 화면인지(터미널을 덮은 화면에서는 막혀 있다). */
  shortcuts: boolean;
};

export function LayoutBar({ tree, maximized, saved, ...props }: Props) {
  const current = presetOf(tree);
  const now = JSON.stringify(tree);
  const match = saved.find((s) => JSON.stringify(s.tree) === now);
  const side = current === 3 && tree.type === "split" ? (tree.dir === "row" ? "왼쪽" : "위") : "";
  const text = PRESETS.find((p) => p.n === current)?.text ?? `${leaves(tree).length}칸`;
  return (
    <div className="layout-bar">
      <div
        className="layout-presets"
        role="group"
        aria-label="분할 레이아웃"
        title="터미널에서 Ctrl+F6을 누르면 여기로 와요"
      >
        {PRESETS.map((p) => (
          <button
            key={p.n}
            className={`btn ${current === p.n ? "pressed" : "ghost"}`}
            aria-label={p.button}
            aria-pressed={current === p.n}
            onClick={() => props.onPreset(p.n)}
          >
            <LayoutIcon panes={p.n} />
          </button>
        ))}
      </div>
      <AddPane canSplit={props.canSplit} onSplit={props.onSplit} shortcuts={props.shortcuts} />
      <button className="btn ghost icon-btn" aria-label="좌우 ↔ 상하" title="좌우 ↔ 상하" onClick={props.onTranspose} disabled={tree.type === "pane"}>
        <SwapIcon />
      </button>
      <span className="dim layout-name">
        {maximized ? "최대화" : side ? `${text} · ${side} 크게` : text}
      </span>
      <button className="btn ghost" title="저장된 화면" aria-label={`저장된 화면: ${match?.name ?? "저장 · 불러오기"}`} onClick={props.onOpenSaved}>
        <span className="layout-save-text">{match?.name ?? "저장"} </span>▾
      </button>
    </div>
  );
}

type DialogProps = {
  saved: SavedLayout[];
  onSave: (name: string) => Promise<void>;
  onLoad: (layout: SavedLayout) => void;
  onDelete: (id: string) => Promise<void>;
  onClose: () => void;
};

export function LayoutDialog({ saved, ...props }: DialogProps) {
  const [name, setName] = useState("");
  // 지우기 전에 한 번 더 누르게 한다.
  const [confirming, setConfirming] = useState<string>();
  const [error, setError] = useState<string>();
  return (
    <Dialog
      title="저장된 화면"
      description="지금 화면 배치와 패널에 연 세션을 이름으로 저장해요. 같은 이름은 덮어써요."
      submit="지금 화면 저장"
      onClose={props.onClose}
      onSubmit={() => props.onSave(name)}
    >
      <div className="field">
        <label htmlFor="layout-name">이름</label>
        <input
          id="layout-name"
          className="input"
          data-autofocus
          maxLength={40}
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
      </div>
      {saved.length > 0 && (
        <ul className="layout-list">
          {saved.map((s) => (
            <li key={s.id}>
              <span className="grow">{s.name}</span>
              <button
                type="button"
                className="btn"
                aria-label={`${s.name} 불러오기`}
                onClick={() => props.onLoad(s)}
              >
                불러오기
              </button>
              <button
                type="button"
                className={`btn ${confirming === s.id ? "danger" : "ghost"}`}
                aria-label={`${s.name} ${confirming === s.id ? "삭제 확인" : "삭제"}`}
                onClick={() => {
                  if (confirming !== s.id) return setConfirming(s.id);
                  setError(undefined);
                  props.onDelete(s.id).catch((e) => setError(String(e)));
                }}
              >
                {confirming === s.id ? "삭제 확인" : "삭제"}
              </button>
            </li>
          ))}
        </ul>
      )}
      {error && (
        <div className="dialog-error" role="alert">
          {error}
        </div>
      )}
    </Dialog>
  );
}
