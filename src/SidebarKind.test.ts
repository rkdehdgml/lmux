import { expect, test } from "vitest";
import type { SessionRecord } from "./api";
import { kindLabel } from "./Sidebar";

const rec = (agent: SessionRecord["agent"], shell: string, tmuxPaneId?: string | null): SessionRecord => ({
  id: "s1", projectId: "p1", name: "n", shell, agent, customCommand: "", tmuxPaneId,
});
const shells = [
  { id: "powershell", name: "PowerShell" },
  { id: "wsl:Ubuntu", name: "WSL Ubuntu" },
] as never;

test("세션 이름 밑 종류: 무엇이 도는지 · 어떤 셸인지(· tmux)", () => {
  expect(kindLabel(rec("claude", "powershell"), shells)).toBe("Claude · PowerShell");
  expect(kindLabel(rec("codex", "wsl:Ubuntu", "%2"), shells)).toBe("Codex · WSL Ubuntu · tmux");
  expect(kindLabel(rec("none", "powershell"), shells)).toBe("셸 · PowerShell");
  expect(kindLabel(rec("custom", "cmd"), shells)).toBe("사용자 명령 · cmd");
});
