import { useEffect, useRef, useState } from "react";
import type { Project, SessionRecord, StoredState } from "./api";
import { groupByProject } from "./model";
import { itemsOf } from "./Sidebar";

/** 사이드바에 보이는 순서의 세션들(묶음은 첫 멤버 자리에 멤버 순서대로). Ctrl+Tab·Ctrl+J·Ctrl+K가 쓴다. */
export function sidebarOrder(state: StoredState): SessionRecord[] {
  return groupByProject(state).flatMap(({ sessions }) =>
    itemsOf(sessions, state.groups ?? []).flatMap((item) => ("group" in item ? item.members : [item.session])),
  );
}

type Props = {
  /** 사이드바 순서. */
  sessions: SessionRecord[];
  projects: Project[];
  onPick: (id: string) => void;
  onClose: () => void;
};

/** Ctrl+K: 세션 이름·프로젝트로 거르고 ↑↓·Enter로 연다. Esc는 `<dialog>`가 처리한다. */
export default function QuickSwitch({ sessions, projects, onPick, onClose }: Props) {
  const ref = useRef<HTMLDialogElement>(null);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);

  useEffect(() => {
    const dialog = ref.current!;
    if (!dialog.open) dialog.showModal();
    return () => dialog.close();
  }, []);

  const projectName = (s: SessionRecord) => projects.find((p) => p.id === s.projectId)?.name ?? "";
  const q = query.trim().toLowerCase();
  const found = sessions.filter((s) => !q || `${s.name} ${projectName(s)}`.toLowerCase().includes(q));
  const at = Math.min(active, found.length - 1);
  const list = useRef<HTMLUListElement>(null);
  // ↑↓로 고른 항목이 목록 밖으로 가려지지 않게 따라 내린다.
  useEffect(() => {
    list.current?.querySelector('[aria-selected="true"]')?.scrollIntoView?.({ block: "nearest" });
  }, [at, query]);

  const onKey = (e: React.KeyboardEvent) => {
    if (e.nativeEvent.isComposing) return; // 한글 조합·후보 선택 중의 키는 IME 몫
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (found.length) setActive((at + (e.key === "ArrowDown" ? 1 : -1) + found.length) % found.length);
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (found[at]) onPick(found[at].id);
    }
  };

  return (
    <dialog
      ref={ref}
      className="dialog quick-switch"
      aria-label="세션 찾아 열기"
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
    >
      <input
        className="quick-switch-input"
        aria-label="세션 찾기"
        placeholder="세션 이름이나 프로젝트로 찾기"
        autoFocus
        value={query}
        onChange={(e) => {
          setQuery(e.target.value);
          setActive(0);
        }}
        onKeyDown={onKey}
      />
      <ul ref={list} className="quick-switch-list" role="listbox" aria-label="세션">
        {found.map((s, i) => (
          <li
            key={s.id}
            role="option"
            aria-selected={i === at}
            className={`quick-switch-item${i === at ? " active" : ""}`}
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => onPick(s.id)}
          >
            <span className="quick-switch-name">{s.name}</span>
            <span className="quick-switch-project">{projectName(s)}</span>
          </li>
        ))}
        {found.length === 0 && <li className="quick-switch-none">맞는 세션이 없어요</li>}
      </ul>
    </dialog>
  );
}
