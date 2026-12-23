import { Fragment, useEffect, useId, useRef, useState } from "react";
import type { Project, SessionGroup, SessionRecord, StoredState } from "./api";
import { groupByProject } from "./model";
import { itemsOf } from "./Sidebar";
import type { QuickCommand } from "./quickItems";
import "./quick.css";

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
  groups?: SessionGroup[];
  /** 없으면 묶음은 결과에 나오지 않는다. */
  onOpenGroup?: (g: SessionGroup) => void;
  commands?: QuickCommand[];
};

type Entry = { key: string; section: string; label: string; detail?: string; keys?: string; search: string; act: () => void };

const SECTIONS = ["대화방", "봇", "프로젝트", "명령", "설정"] as const;

/** Ctrl+K: 세션·묶음·명령을 거르고 ↑↓·Enter로 연다. Esc는 `<dialog>`가 처리한다. */
export default function QuickSwitch({ sessions, projects, onPick, onClose, groups, onOpenGroup, commands }: Props) {
  const ref = useRef<HTMLDialogElement>(null);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const id = useId();

  useEffect(() => {
    const dialog = ref.current!;
    if (!dialog.open) dialog.showModal();
    return () => dialog.close();
  }, []);

  const projectName = (projectId: string) => projects.find((p) => p.id === projectId)?.name ?? "";
  const shownGroups = onOpenGroup ? (groups ?? []) : [];
  const extended = shownGroups.length > 0 || !!commands?.length;
  const entries: Entry[] = [
    ...sessions.map((s) => ({
      key: `s:${s.id}`,
      section: "세션",
      label: s.name,
      detail: projectName(s.projectId),
      search: `${s.name} ${projectName(s.projectId)}`,
      act: () => onPick(s.id),
    })),
    ...shownGroups.map((g) => ({
      key: `g:${g.id}`,
      section: "묶음",
      label: g.name,
      detail: projectName(g.projectId),
      search: `${g.name} ${projectName(g.projectId)}`,
      act: () => {
        onClose();
        onOpenGroup!(g);
      },
    })),
    ...SECTIONS.flatMap((section) =>
      (commands ?? [])
        .filter((c) => c.section === section)
        .map((c) => ({
          key: `c:${c.id}`,
          section,
          label: c.label,
          keys: c.keys,
          search: c.label,
          // 닫기가 먼저다. run이 새 창을 열면 그 뒤에 닫을 때 같이 지워진다.
          act: () => {
            onClose();
            c.run();
          },
        })),
    ),
  ];
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const found = entries.filter((e) => words.every((w) => e.search.toLowerCase().includes(w)));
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
      found[at]?.act();
    }
  };

  return (
    <dialog
      ref={ref}
      className="dialog quick-switch"
      aria-label={extended ? "찾아 열기" : "세션 찾아 열기"}
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
    >
      <input
        className="quick-switch-input"
        aria-label="세션 찾기"
        placeholder={extended ? "세션, 프로젝트, 명령 찾기" : "세션 이름이나 프로젝트로 찾기"}
        aria-controls={`${id}list`}
        aria-activedescendant={at >= 0 ? `${id}${at}` : undefined}
        autoFocus
        value={query}
        onChange={(e) => {
          setQuery(e.target.value);
          setActive(0);
        }}
        onKeyDown={onKey}
      />
      <ul ref={list} id={`${id}list`} className="quick-switch-list" role="listbox" aria-label={extended ? "찾기 결과" : "세션"}>
        {found.map((e, i) => (
          <Fragment key={e.key}>
            {extended && e.section !== found[i - 1]?.section && (
              <li role="presentation" className="quick-switch-section">
                {e.section}
              </li>
            )}
            <li
              id={`${id}${i}`}
              role="option"
              aria-selected={i === at}
              className={`quick-switch-item${i === at ? " active" : ""}`}
              onMouseDown={(ev) => ev.preventDefault()}
              onClick={e.act}
            >
              <span className="quick-switch-name">{e.label}</span>
              {e.detail !== undefined && <span className="quick-switch-project">{e.detail}</span>}
              {e.keys && <kbd>{e.keys}</kbd>}
            </li>
          </Fragment>
        ))}
        {found.length === 0 && <li className="quick-switch-none">{extended ? "찾는 것이 없어요" : "맞는 세션이 없어요"}</li>}
      </ul>
    </dialog>
  );
}
