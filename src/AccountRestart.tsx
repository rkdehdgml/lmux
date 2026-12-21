import { useState } from "react";
import { accountChoices, defaultLabel, optionLabel } from "./sessionAccounts";
import { type ClaudeSwitchInfo, type SessionRecord } from "./api";
import { Dialog } from "./Dialog";

type Props = {
  session: SessionRecord;
  infos: ClaudeSwitchInfo[];
  /** 계정을 저장한다. 거절되면 창을 유지한다. */
  onSave: (account: string | null) => Promise<void>;
  /** 저장 뒤 그 세션만 다시 시작한다. */
  onRestart: () => void;
  onClose: () => void;
};

/** 이 세션만 다른 계정으로 같은 대화를 이어서 다시 연다. */
export function AccountRestart({ session, infos, onSave, onRestart, onClose }: Props) {
  const { current, options } = accountChoices(infos, session.shell);
  const own = session.account?.toLowerCase() ?? "";
  const [choice, setChoice] = useState(own);
  // 세션의 계정이 선택지에 없어도(등록 해제 등) 현재 값은 보여 준다.
  const list = own && !options.includes(own) ? [own, ...options] : options;
  return (
    <Dialog
      title="계정 바꿔 다시 시작"
      description="이 세션만 다른 계정으로 같은 대화를 이어서 다시 열어요. 다른 세션과 기본 로그인은 그대로예요. 작업 중이면 중단돼요."
      submit="다시 시작"
      onClose={onClose}
      onSubmit={async () => {
        await onSave(choice || null);
        onClose();
        onRestart();
      }}
    >
      <div className="field">
        <label htmlFor="ar-account">계정</label>
        <select id="ar-account" className="input" value={choice} onChange={(e) => setChoice(e.target.value)} data-autofocus>
          <option value="">{defaultLabel(current)}</option>
          {list.map((e) => (
            <option key={e} value={e}>
              {optionLabel(e, current)}
              {e === own ? " (현재)" : ""}
            </option>
          ))}
        </select>
        <span className="hint dim">현재: {own || defaultLabel(current)}</span>
      </div>
    </Dialog>
  );
}
