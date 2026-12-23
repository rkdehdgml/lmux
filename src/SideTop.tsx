import type { ReactNode } from "react";
import { BotIcon, HomeIcon, Logo, PlusIcon, SearchIcon, SidebarIcon, VaultIcon, WorkflowIcon } from "./icons";
import type { Page, Screen } from "./screen";

/** 왼쪽 위에서 고르는 두 자리. 터미널로 일하는 "작업"과 봇과 이야기하는 "채팅". */
export type Space = "work" | "chat";

const cap = (n: number) => (n > 99 ? "99+" : n);

/** 사이드바 맨 위 한 줄: 로고(누르면 홈)와 접기. 사이드바를 접으면 같은 것이 상단 줄 왼쪽에 온다. */
export function SideHead({ open, onHome, onToggle }: { open: boolean; onHome: () => void; onToggle: () => void }) {
  return (
    <>
      <button type="button" className="brand" aria-label="Lmux 홈" title="홈" onClick={onHome}>
        <Logo />
        <span className="brand-text">Lmux</span>
      </button>
      <button type="button" className="btn ghost icon-btn side-toggle" aria-label="사이드바 접기 · 펴기" title="사이드바 접기 · 펴기 (Ctrl+B)" aria-pressed={open} onClick={onToggle}>
        <SidebarIcon open={open} />
      </button>
    </>
  );
}

/** 작업 | 채팅. `unread`는 채팅에서 아직 읽지 않은 메시지 수. */
export function SpaceTabs({ space, unread, onSpace }: { space: Space; unread: number; onSpace: (space: Space, byKey?: boolean) => void }) {
  const tabs: { id: Space; label: string }[] = [
    { id: "work", label: "작업" },
    { id: "chat", label: "채팅" },
  ];
  return (
    <div className="space-tabs" role="tablist" aria-label="작업과 채팅">
      {tabs.map((t) => (
        <button
          key={t.id}
          type="button"
          role="tab"
          aria-selected={space === t.id}
          tabIndex={space === t.id ? 0 : -1}
          aria-label={t.id === "chat" && unread > 0 ? `채팅 · 읽지 않은 메시지 ${unread}` : t.label}
          onClick={() => onSpace(t.id)}
          onKeyDown={(e) => {
            if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
            e.preventDefault();
            onSpace(t.id === "work" ? "chat" : "work", true);
            const other = [...e.currentTarget.parentElement!.children].find((c) => c !== e.currentTarget);
            if (other instanceof HTMLElement) other.focus();
          }}
        >
          {t.label}
          {t.id === "chat" && unread > 0 && <span className="count-badge">{cap(unread)}</span>}
        </button>
      ))}
    </div>
  );
}

type RowProps = { icon: ReactNode; label: string; keys?: string; pressed?: boolean; title?: string; disabled?: boolean; onClick: () => void };

export function SideRow({ icon, label, keys, pressed, title, disabled, onClick }: RowProps) {
  return (
    <button type="button" className="side-row" aria-pressed={pressed} title={title ?? (keys ? `${label} (${keys.replace(" ", "+")})` : label)} disabled={disabled} onClick={onClick}>
      {icon}
      <span className="side-row-text">{label}</span>
      {keys && <kbd aria-hidden="true">{keys}</kbd>}
    </button>
  );
}

type WorkMenuProps = {
  screen: Screen;
  /** 워크플로·옵시디언 메뉴를 보일지(설정에서 끄면 숨긴다. 저장하지 않은 노트가 있으면 남긴다). */
  menus: boolean;
  onNewSession: () => void;
  onFind: () => void;
  onScreen: (page: Page) => void;
};

const PAGES: { id: Page; label: string; icon: ReactNode }[] = [
  { id: "home", label: "홈", icon: <HomeIcon /> },
  { id: "wf", label: "워크플로", icon: <WorkflowIcon /> },
  { id: "ob", label: "옵시디언", icon: <VaultIcon /> },
];

/** "작업"의 메뉴: 여는 것 둘과 화면을 바꾸는 것 셋. 켜진 화면을 한 번 더 누르면 터미널로 돌아간다. */
export function WorkMenu({ screen, menus, ...on }: WorkMenuProps) {
  return (
    <nav className="side-menu" aria-label="주 메뉴">
      <SideRow icon={<PlusIcon />} label="새 세션" keys="Ctrl N" onClick={on.onNewSession} />
      <SideRow icon={<SearchIcon />} label="찾기" title="세션 · 명령 찾기 (Ctrl+K)" keys="Ctrl K" onClick={on.onFind} />
      {PAGES.filter((p) => menus || p.id === "home").map((p) => (
        <SideRow
          key={p.id}
          icon={p.icon}
          label={p.label}
          pressed={screen === p.id}
          title={screen === p.id ? `${p.label} · 한 번 더 누르면 터미널로 돌아가요` : p.label}
          onClick={() => on.onScreen(p.id)}
        />
      ))}
    </nav>
  );
}

/** "채팅"의 메뉴. */
export function ChatMenu({ noBots, ...on }: { noBots: boolean; onNewRoom: () => void; onNewBot: () => void; onFind: () => void }) {
  return (
    <nav className="side-menu" aria-label="채팅 메뉴">
      <SideRow icon={<PlusIcon />} label="새 대화방" title={noBots ? "먼저 봇을 만들어 주세요" : "새 대화방"} disabled={noBots} onClick={on.onNewRoom} />
      <SideRow icon={<BotIcon />} label="새 봇" onClick={on.onNewBot} />
      <SideRow icon={<SearchIcon />} label="찾기" title="대화방 · 세션 · 명령 찾기 (Ctrl+K)" keys="Ctrl K" onClick={on.onFind} />
    </nav>
  );
}
