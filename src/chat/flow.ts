import type { Workflow, WorkflowRun } from "../api";
import type { Bot, Flow, Room } from "./api";

/** 담당 봇을 정하지 않은 에이전트 단계에 방의 봇을 순서대로 넣는다. */
export function fillOwners(workflow: Workflow, owners: Record<string, string>, members: Bot[]): Record<string, string> {
  if (!members.length) return {};
  const steps = workflow.nodes.filter((n) => n.agent !== "user");
  return Object.fromEntries(steps.map((n, i) => [n.id, members.some((b) => b.id === owners[n.id]) ? owners[n.id] : members[i % members.length].id]));
}

/** 단계의 에이전트·모델·스킬을 담당 봇의 것으로 바꾼 워크플로. Rust `flow::with_owners`와 같다(지침은 백엔드가 붙인다). */
export function withOwners(workflow: Workflow, owners: Record<string, string>, bots: Bot[]): Workflow {
  return {
    ...workflow,
    nodes: workflow.nodes.map((n) => {
      const id = owners[n.id];
      if (n.agent === "user" || !id) return n;
      const bot = bots.find((b) => b.id === id);
      if (!bot) throw new Error(`"${n.title}" 단계를 맡은 봇이 지워졌어요. 담당을 다시 골라 주세요`);
      const kept = n.agent === bot.agent;
      return {
        ...n,
        agent: bot.agent,
        model: bot.model,
        account: kept && bot.agent === "claude" ? n.account : "",
        readonly: bot.agent === "codex" && (bot.permission === "read" || (kept && n.readonly)),
        skills: [...new Set([...(kept ? n.skills : []), ...bot.skills])],
      };
    }),
  };
}

export const newFlow = (workflow: Workflow, members: Bot[]): Flow => ({ workflowId: workflow.id, owners: fillOwners(workflow, {}, members), notify: true, confirm: true });

export const runOf = (room: Room, runs: WorkflowRun[]): WorkflowRun | undefined => (room.runKey ? runs.find((r) => r.key === room.runKey) : undefined);

export type StepLook = { state: "done" | "run" | "wait" | "idle"; label: string };
export function stepLook(run: WorkflowRun | undefined, nodeId: string, waiting: boolean): StepLook {
  const s = run?.nodeState[nodeId];
  if (s === "done") return { state: "done", label: "완료" };
  if (waiting) return { state: "wait", label: "확인을 기다려요" };
  if (s === "run") return { state: "run", label: "진행 중" };
  return { state: "idle", label: "대기" };
}
