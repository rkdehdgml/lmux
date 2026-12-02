import { expect, test } from "vitest";
import type { SessionRecord } from "./api";
import { tmuxBadge } from "./SessionPanel";

const rec = (shell: string, tmuxPaneId?: string | null): SessionRecord => ({
  id: "s1", projectId: "p1", name: "n", shell, agent: "none", customCommand: "", tmuxPaneId,
});

test("WSL 세션만 tmux 표시가 붙고, 실행 전에는 없음으로 단정하지 않는다", () => {
  expect(tmuxBadge(rec("wsl:Ubuntu", "%3"), "running")).toBe("tmux");
  expect(tmuxBadge(rec("wsl:Ubuntu", null), "running")).toBe("tmux 없음");
  expect(tmuxBadge(rec("wsl:Ubuntu", null), "idle")).toBeNull();
  expect(tmuxBadge(rec("powershell", null), "running")).toBeNull();
});
