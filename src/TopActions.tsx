import { BellIcon, ChangesIcon } from "./icons";

type Props = {
  /** 확인이 필요한 수. */
  need: number;
  /** "변경"을 눌렀을 때 열릴 프로젝트 이름. 프로젝트가 하나도 없으면 비운다. */
  changesOf?: string;
  /** 변경 사항 페이지가 열려 있는지. 한 번 더 누르면 보던 화면으로 돌아간다. */
  open: boolean;
  onNeed: () => void;
  onChanges: () => void;
};

/** 상단 줄 오른쪽(창 단추 앞): 확인할 것과 변경 사항. 작업과 채팅 어디에서나 같은 자리에 있다. */
export function TopActions({ need, changesOf, open, onNeed, onChanges }: Props) {
  const changes = changesOf ? `변경 사항 · ${changesOf}` : "변경 사항";
  return (
    <div className="top-actions">
      <button type="button" className="tool" data-need-anchor aria-label={`확인 필요 ${need}`} aria-haspopup="dialog" title={`확인 필요 ${need}`} onClick={onNeed}>
        <BellIcon />
        <span className="tool-text">확인</span>
        {need > 0 && <span className="count-badge need">{need > 99 ? "99+" : need}</span>}
      </button>
      <button type="button" className="tool" data-changes-anchor aria-label={changes} aria-pressed={open} title={open ? "변경 사항을 닫고 돌아가기 (Ctrl+Shift+G)" : `${changes} (Ctrl+Shift+G)`} disabled={!changesOf && !open} onClick={onChanges}>
        <ChangesIcon />
        <span className="tool-text">변경</span>
      </button>
    </div>
  );
}
