function Icon({ d }: { d: string }) {
  return (
    <svg className="icon" viewBox="0 0 24 24" aria-hidden="true">
      <path d={d} />
    </svg>
  );
}

export const PlusIcon = () => <Icon d="M12 5v14M5 12h14" />;
export const SearchIcon = () => <Icon d="M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM16 16l4 4" />;
/** 사이드바 접기 · 펴기: 왼쪽 칸을 표시한 네모. 펴져 있으면 그 칸을 채운다. */
export const SidebarIcon = ({ open }: { open: boolean }) => (
  <svg className="icon" viewBox="0 0 24 24" aria-hidden="true">
    <rect x="3" y="5" width="18" height="14" rx="2.5" />
    {open && <path className="fill" d="M4 7.5A1.5 1.5 0 0 1 5.5 6H9v12H5.5A1.5 1.5 0 0 1 4 16.5z" />}
    <path d="M9 5v14" />
  </svg>
);
/* 왼쪽 메뉴 */
export const HomeIcon = () => <Icon d="M4 11l8-7 8 7v9h-6v-6h-4v6H4z" />;
export const WorkflowIcon = () => (
  <Icon d="M10 3h4a1.5 1.5 0 0 1 1.5 1.5v2A1.5 1.5 0 0 1 14 8h-4a1.5 1.5 0 0 1-1.5-1.5v-2A1.5 1.5 0 0 1 10 3zM4 16h4a1.5 1.5 0 0 1 1.5 1.5v2A1.5 1.5 0 0 1 8 21H4a1.5 1.5 0 0 1-1.5-1.5v-2A1.5 1.5 0 0 1 4 16zM16 16h4a1.5 1.5 0 0 1 1.5 1.5v2A1.5 1.5 0 0 1 20 21h-4a1.5 1.5 0 0 1-1.5-1.5v-2A1.5 1.5 0 0 1 16 16zM12 8v4M6 16v-4h12v4" />
);
export const VaultIcon = () => <Icon d="M13 2.5l6 6-1.2 8.4L12 21.5l-6-4.6-1.2-8.4zM13 2.5L12 21.5M7 8.5l5 3.5 7-3.5" />;
export const BellIcon = () => <Icon d="M12 3.5a6 6 0 0 1 6 6v5l2 3H4l2-3v-5a6 6 0 0 1 6-6zM10 20.5h4" />;
export const ChangesIcon = () => (
  <Icon d="M7 6.5v11M7 11h6a4 4 0 0 0 4-4v-.5M7 2.8a1.8 1.8 0 1 0 0 3.7 1.8 1.8 0 0 0 0-3.7zM17 2.8a1.8 1.8 0 1 0 0 3.7 1.8 1.8 0 0 0 0-3.7zM7 17.5a1.8 1.8 0 1 0 0 3.7 1.8 1.8 0 0 0 0-3.7z" />
);
/** 봇(사람 모양) */
export const BotIcon = () => <Icon d="M12 4.5a3.8 3.8 0 1 0 0 7.6 3.8 3.8 0 0 0 0-7.6zM4.8 20a7.2 7.2 0 0 1 14.4 0" />;
/** 작업 모드(방패와 체크) */
export const ModeIcon = () => <Icon d="M12 3l7 3v5.5c0 4.4-3 7.6-7 9.5-4-1.900-7-5.100-7-9.500V6zM9 12l2.200 2.200L15.200 10" />;
export const SendIcon = () => <Icon d="M12 19V5M6 11l6-6 6 6" />;
export const ChatIcon = () => <Icon d="M5 5h14a1.5 1.5 0 0 1 1.5 1.5v9A1.5 1.5 0 0 1 19 17h-7l-4.5 3.5V17H5a1.5 1.5 0 0 1-1.5-1.5v-9A1.5 1.5 0 0 1 5 5z" />;
/** 오른쪽 칸 열고 닫기(방 설정) */
export const PanelIcon = () => <Icon d="M5.5 5h13A2.5 2.5 0 0 1 21 7.5v9a2.5 2.5 0 0 1-2.5 2.5h-13A2.5 2.5 0 0 1 3 16.5v-9A2.5 2.5 0 0 1 5.5 5zM15 5v14" />;
export const StopIcon = () => <Icon d="M7 7h10v10H7z" />;
export const PencilIcon = () => <Icon d="M4 20h4L19 9l-4-4L4 16v4zM14 6l4 4" />;
export const CloseIcon = () => <Icon d="M6 6l12 12M18 6L6 18" />;
export const FolderIcon = () => (
  <Icon d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
);
export const FileIcon = () => <Icon d="M6 3h8l4 4v14H6zM14 3v4h4" />;
/** 전체 펼치기·접기: 겹친 네모 안의 더하기·빼기 */
export const ExpandAllIcon = () => <Icon d="M5.5 7h9A2.5 2.5 0 0 1 17 9.5v9a2.5 2.5 0 0 1-2.5 2.5h-9A2.5 2.5 0 0 1 3 18.5v-9A2.5 2.5 0 0 1 5.5 7zM7 3h11.5A2.5 2.5 0 0 1 21 5.5V17M10 11v6M7 14h6" />;
export const CollapseAllIcon = () => <Icon d="M5.5 7h9A2.5 2.5 0 0 1 17 9.5v9a2.5 2.5 0 0 1-2.5 2.5h-9A2.5 2.5 0 0 1 3 18.5v-9A2.5 2.5 0 0 1 5.5 7zM7 3h11.5A2.5 2.5 0 0 1 21 5.5V17M7 14h6" />;
/** 변경된 것만 보기: 깔때기 */
export const FilterIcon = () => <Icon d="M3.5 5h17l-6.7 8v6.5l-3.6-2V13z" />;
export const ChevronIcon = () => <Icon d="M9 6l6 6-6 6" />;
/** 묶음(분할 화면) 표시: 좌우로 나뉜 칸 */
export const SplitIcon = () => <Icon d="M4 5h16v14H4zM12 5v14" />;
/** 고정(핀) */
export const PinIcon = () => <Icon d="M12 17v5M9 3h6l-1 6 4 4H6l4-4z" />;
export const TrashIcon = () => (
  <Icon d="M4 7h16M9 7V5h6v2M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12M10 11v6M14 11v6" />
);

const LAYOUTS = {
  1: "",
  2: "M12 4v16",
  3: "M12 4v16M12 12h8",
  4: "M12 4v16M4 12h16",
};
export const LayoutIcon = ({ panes }: { panes: 1 | 2 | 3 | 4 }) => (
  <Icon d={`M6 4h12a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z${LAYOUTS[panes]}`} />
);
/** 패널 추가 메뉴: 오른쪽(`row`)·아래(`col`)에 더할 자리. */
export const AddPaneIcon = ({ dir }: { dir: "row" | "col" }) => (
  <Icon d={`M5 5h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z${dir === "row" ? "M12 5v14M14.5 12h4M16.5 10v4" : "M3 12h18M10 15.5h4M12 13.5v4"}`} />
);
export const SwapIcon = () => <Icon d="M7 4v16M17 4v16M4 7h3M17 17h3" />;
export function PhoneIcon() {
  return <Icon d="M17 2H7a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V4a2 2 0 0 0-2-2ZM12 18h.01" />;
}
/** 업데이트(내려받기 화살표) */
export const DownloadIcon = () => <Icon d="M12 4v11M7.5 10.5L12 15l4.5-4.5M5 19.5h14" />;

export function GearIcon() {
  return (
    <svg className="icon" viewBox="0 0 24 24" aria-hidden="true">
      <circle cx="12" cy="12" r="3" />
      <path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z" />
    </svg>
  );
}

export function Logo() {
  return (
    <span className="logo">
      <svg className="icon" viewBox="0 0 24 24" aria-hidden="true">
        <rect x="3" y="3" width="8" height="8" rx="2" />
        <rect x="13" y="3" width="8" height="8" rx="2" />
        <rect x="3" y="13" width="8" height="8" rx="2" />
        <rect x="13" y="13" width="8" height="8" rx="2" />
      </svg>
    </span>
  );
}
