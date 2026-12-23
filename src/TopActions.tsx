import { BellIcon, ChangesIcon } from "./icons";

type Props = {
  /** 확인이 필요한 수. */
  need: number;
  /** "변경"을 눌렀을 때 열릴 프로젝트 이름. 프로젝트가 하나도 없으면 비운다. */
  changesOf?: string;
  /** 단축키가 되는 화면인지(터미널을 덮은 화면에서는 막혀 있다). */
  keys: boolean;
  onNeed: () => void;
  onChanges: () => void;
};

/** 상단 줄 오른쪽(창 단추 앞): 확인할 것과 변경 사항. 작업과 채팅 어디에서나 같은 자리에 있다. */
export function TopActions({ need, changesOf, keys, onNeed, onChanges }: Props) {
  const changes = changesOf ? `변경 사항 · ${changesOf}` : "변경 사항";
  return (
    <div className="top-actions">
      <button type="button" className="tool" data-need-anchor aria-label={`확인 필요 ${need}`} aria-haspopup="dialog" title={`확인 필요 ${need}`} onClick={onNeed}>
        <BellIcon />
        <span className="tool-text">확인</span>
        {need > 0 && <span className="count-badge need">{need > 99 ? "99+" : need}</span>}
      </button>
      <button type="button" className="tool" aria-label={changes} aria-haspopup="dialog" title={keys ? `${changes} (Ctrl+Shift+G)` : changes} disabled={!changesOf} onClick={onChanges}>
        <ChangesIcon />
        <span className="tool-text">변경</span>
      </button>
    </div>
  );
}
