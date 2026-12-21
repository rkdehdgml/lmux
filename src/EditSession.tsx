import { useState } from "react";
import { AGENTS, type Agent, type ClaudeSwitchInfo, type SessionRecord } from "./api";
import { Dialog } from "./Dialog";
import { accountChoices, defaultLabel, optionLabel } from "./sessionAccounts";

export type SessionEdit = { name: string; agent: Agent; customCommand: string; account: string | null };

type Props = {
  session: SessionRecord;
  infos: ClaudeSwitchInfo[];
  /** 저장한다. 거절되면 창을 유지한다. 에이전트·계정이 바뀌면 호출한 쪽이 세션을 다시 연다. */
  onSave: (edit: SessionEdit) => Promise<void>;
  onClose: () => void;
};

/** 세션의 이름·에이전트·계정을 한 창에서 고친다(셸은 폴더·대화 기록이 달라 바꾸지 않는다). */
export function EditSession({ session, infos, onSave, onClose }: Props) {
  const [name, setName] = useState(session.name);
  const [agent, setAgent] = useState<Agent>(session.agent);
  const [command, setCommand] = useState(session.customCommand);
  const own = session.account?.toLowerCase() ?? "";
  const [account, setAccount] = useState(own);
  const { current, options, hasOther } = accountChoices(infos, session.shell);
  const list = own && !options.includes(own) ? [own, ...options] : options;
  const agentChanged = agent !== session.agent || (agent === "custom" && command.trim() !== session.customCommand);
  const accountChanged = agent === "claude" && account !== own;
  return (
    <Dialog
      title="세션 수정"
      description={`${session.name} · 셸은 바꿀 수 없어요`}
      submit={agentChanged || accountChanged ? "저장하고 다시 시작" : "저장"}
      onClose={onClose}
      onSubmit={async () => {
        await onSave({
          name,
          agent,
          customCommand: agent === "custom" ? command : "",
          account: agent === "claude" && account ? account : null,
        });
        onClose();
      }}
    >
      <div className="field">
        <label htmlFor="es-name">세션 이름</label>
        <input id="es-name" className="input" value={name} maxLength={80} onChange={(e) => setName(e.target.value)} data-autofocus required />
      </div>
      <div className="field">
        <label htmlFor="es-agent">에이전트</label>
        <select id="es-agent" className="input" value={agent} onChange={(e) => setAgent(e.target.value as Agent)}>
          {AGENTS.map((a) => (
            <option key={a.id} value={a.id}>
              {a.name}
            </option>
          ))}
        </select>
        {agent === "custom" && (
          <input
            className="input mono"
            aria-label="실행할 명령"
            placeholder="셸에서 실행할 명령"
            value={command}
            onChange={(e) => setCommand(e.target.value)}
            required
          />
        )}
        {agent !== session.agent && (
          <span className="hint dim">에이전트를 바꾸면 도는 세션을 끝내고 새로 열어요. 이전 대화는 이어받지 못해요.</span>
        )}
      </div>
      {agent === "claude" && (hasOther || own) && (
        <div className="field">
          <label htmlFor="es-account">계정</label>
          <select id="es-account" className="input" value={account} onChange={(e) => setAccount(e.target.value)}>
            <option value="">{defaultLabel(current)}</option>
            {list.map((e) => (
              <option key={e} value={e}>
                {optionLabel(e, current)}
                {e === own ? " (현재)" : ""}
              </option>
            ))}
          </select>
        </div>
      )}
    </Dialog>
  );
}
