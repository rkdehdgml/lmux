import { AccountSwitch } from "./ClaudeSwitch";

/** Codex 계정 전환(`auth.json` 교체 → `codex resume`). 화면은 Claude 전환과 같다. */
export default function CodexSwitch({ onNotice }: { onNotice: (message: string) => void }) {
  return <AccountSwitch kind="codex" onNotice={onNotice} />;
}
