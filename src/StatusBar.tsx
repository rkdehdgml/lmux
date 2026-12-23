import type { AccountSummary } from "./api";
import { GearIcon, PhoneIcon } from "./icons";
import { UsageBar } from "./UsageBar";

type Props = {
  usages: AccountSummary[];
  mobileActive: boolean;
  /** 전체를 덮는 창이 떠 있는 동안 누를 수 없게 한다. */
  inert?: boolean;
  onOpenAccounts: () => void;
  onPhone: () => void;
  onSettings: () => void;
};

/** 맨 아래 상태 줄(D153): 왼쪽은 계정 사용량(누르면 계정 창), 오른쪽은 휴대폰과 설정. */
export function StatusBar({ usages, mobileActive, inert, onOpenAccounts, onPhone, onSettings }: Props) {
  const phone = mobileActive ? "휴대폰 연결 · 켜짐" : "휴대폰 연결";
  return (
    <footer className="status-bar" inert={inert} aria-label="상태">
      <UsageBar usages={usages} onOpen={onOpenAccounts} />
      <span className="status-gap" />
      <button type="button" className={`tool${mobileActive ? " live" : ""}`} aria-label={phone} title={phone} onClick={onPhone}>
        <PhoneIcon />
        <span className="tool-text">휴대폰</span>
      </button>
      <button type="button" className="tool" aria-label="설정 (Ctrl+,)" title="설정 (Ctrl+,)" onClick={onSettings}>
        <GearIcon />
        <span className="tool-text">설정</span>
      </button>
    </footer>
  );
}
