import { api, type Shell } from "../api";
import { ENV_LABEL, shellForEnv } from "../workflow";
import { type Launched, launchWorkflow } from "../workflowLaunch";
import { type Bot, chatApi } from "./api";
import { withOwners } from "./flow";
import type { FlowStart } from "./FlowTab";

/** 방의 대화로 워크플로를 시작하고 진행을 방에 연결한다. 세션은 작업 화면의 터미널로 열린다. */
export async function startFlow({ room, workflow, owners, projectId, request }: FlowStart, bots: Bot[], shells: Shell[]): Promise<Launched & { unlinked?: string }> {
  const shell = shellForEnv(workflow.env, shells);
  if (!shell) throw new Error(`${ENV_LABEL[workflow.env]} 셸을 찾지 못했어요`);
  const { state } = await api.appState();
  const project = state.projects.find((p) => p.id === projectId);
  const lessons = project ? await api.lessonsList(project.name).then((l) => l.filter((x) => x.approved).length, () => 0) : 0;
  const launched = await launchWorkflow({
    workflow: withOwners(workflow, owners, bots),
    projectId,
    name: `${room.name}: ${workflow.name}`,
    shell: shellForEnv(workflow.env, shells, project?.defaultShell) ?? shell,
    lessonsOn: lessons > 0,
    owners,
    request,
  });
  // 세션은 이미 열렸다. 방에 잇지 못해도 그 사실만 알리고 세션은 그대로 쓴다.
  const key = launched.groupId ? `g:${launched.groupId}` : `s:${launched.sessionIds[0]}`;
  const unlinked = await chatApi.flowStarted(room.id, key).then(() => undefined, (e) => `워크플로는 시작했지만 이 방에 잇지 못했어요: ${e}`);
  return { ...launched, unlinked };
}
