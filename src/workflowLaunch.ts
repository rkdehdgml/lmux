import { api, type Created, type SessionGroup, type StoredState, type Workflow } from "./api";
import { agentNodes, type Combo, combos, firstComboIndex, validate, comboLabel, MAX_SESSIONS } from "./workflow";

/** cmd용: Codex 시작 인수로 넘어가는 규칙문은 cmd 이스케이프에서 `%`가 전각으로 바뀌므로 `%`를 쓰지 않고 문장으로 안내한다. Rust `cli_call`과 같다. */
export const CMD_CLI = "<LMUX_CLI 경로>";

/** 에이전트가 `lmuxctl`을 부르는 형태(세션 셸에 맞춘다). lmuxctl은 PATH에 없고 환경 변수 `LMUX_CLI`에 경로가 있다. Rust `cli_call`과 같다. */
export const cliCall = (env: Workflow["env"], shell = ""): string =>
  env === "WSL" || shell.startsWith("wsl:") || shell === "gitbash" ? '"$LMUX_CLI"' : shell === "cmd" ? CMD_CLI : "& $env:LMUX_CLI";

/** 시스템 지침으로 주입할 짧은 규칙(사용자 메시지가 아니다). 워크플로 이름 같은 외부 텍스트는 넣지 않는다. 단계별 지시문은 넣지 않는다: 세션이 `context`로 자기 단계만 읽어 간다.
 *  `me`는 이 세션의 `combos(w)` 인덱스(세션이 둘 이상일 때 번호를 알려 준다). */
export function workflowRules(w: Workflow, lessonsOn: boolean, me = 0, shell = ""): string {
  const multi = combos(w).length > 1;
  const cli = cliCall(w.env, shell);
  return [
    `[Lmux 워크플로 · 환경 ${w.env}]${multi ? ` 당신은 세션 [${me + 1}]이에요(세션 이름이 [${me + 1}]로 시작).` : ""}`,
    multi ? "사용자가 요청을 입력하거나 다른 세션에서 handoff가 오기 전에는 아무 작업도 하지 마세요." : "사용자가 요청을 입력하기 전에는 아무 작업도 하지 마세요.",
    `${multi ? "요청이나 handoff를" : "요청을"} 받으면 먼저 \`${cli} context\`로 이 세션이 맡은 현재 단계의 지시만 확인하고 따르세요.`,
    `단계를 시작할 때 \`${cli} step <번호>\`, 끝내면 \`${cli} step <번호> done\`을 실행하세요.`,
    multi
      ? `단계를 끝낸 뒤 다음 단계가 같은 세션이면 이어서, 사용자 확인이면 터미널에서 확인받고, 다른 세션이면 \`${cli} context\`가 알려 준 세션 id로 넘기세요(\`${cli} handoff <id> -\`). id를 알 수 없으면 넘기지 말고 사용자에게 알리세요.`
      : "단계를 끝낸 뒤 다음 단계가 사용자 확인이면 터미널에서 확인받고, 아니면 이어서 진행하세요.",
    cli === CMD_CLI
      ? `lmuxctl은 PATH에 없어요. 위 \`${cli}\`는 환경 변수 LMUX_CLI에 담긴 경로예요. 그 경로를 큰따옴표로 묶어 부르세요.`
      : `lmuxctl은 PATH에 없어요. 반드시 \`${cli}\`로 부르세요.`,
    ...(lessonsOn ? [`작업 전에 \`${cli} lessons\`로 확인된 실수 규칙을 읽으세요.`] : []),
  ].join("\n");
}

/** 문자(코드 포인트) 단위로 자른다. UTF-16 단위로 자르면 이모지가 깨진다. */
export const cut = (t: string, n: number): string => Array.from(t).slice(0, n).join("");

export type Launched = { state: StoredState; sessionIds: string[]; groupId?: string };

type Opts = {
  workflow: Workflow;
  projectId: string;
  /** 묶음(또는 단독 세션) 이름 */
  name: string;
  shell: string;
  lessonsOn: boolean;
  /** 대화방에서 시작할 때: 단계 id → 담당 봇(`workflow`는 이미 그 봇의 설정으로 바꾼 것). */
  owners?: Record<string, string>;
  /** 첫 단계를 맡은 세션에 첫 지시로 넣을 글. */
  request?: string;
};

/** 조합마다 세션을 만들고(2개 이상이면 묶음으로 묶고) `run_start`까지 한다. 중간에 실패하면 만든 세션을 지운다. */
export async function launchWorkflow(o: Opts): Promise<Launched> {
  const bad = validate(o.workflow); // 저장 뒤 바뀐 규칙(지침서 등)에 걸리면 세션 만들기 전에 멈춘다
  if (bad) throw new Error(bad);
  const list: Combo[] = combos(o.workflow);
  if (list.length === 0) throw new Error("Claude 또는 Codex 노드가 하나 이상 필요해요");
  if (list.length > MAX_SESSIONS) throw new Error(`에이전트 단계가 ${list.length}개예요. ${MAX_SESSIONS}개까지만 시작할 수 있어요`);
  const titles = agentNodes(o.workflow).map((n) => n.title.trim());
  const first = firstComboIndex(o.workflow);
  const made: string[] = [];
  let state: StoredState | undefined;
  try {
    for (const [ci, c] of list.entries()) {
      // 대화방에서 넘긴 요청이 없으면 첫 메시지를 넣지 않는다(빈 세션). 규칙은 시스템 지침으로, 단계 지시는 `lmuxctl context`로 읽는다.
      const created: Created = await api.createSession({
        projectId: o.projectId,
        name: cut(list.length === 1 ? o.name : `[${ci + 1}] ${cut(titles[ci] || o.name, 30)} · ${comboLabel(c)}`, 60),
        shell: o.shell,
        agent: c.agent,
        customCommand: "",
        prompt: ci === first ? (o.request ?? "") : "",
        rules: workflowRules(o.workflow, o.lessonsOn, ci, o.shell),
        ...(c.model ? { model: c.model } : {}),
        ...(c.agent === "codex" && c.readonly ? { readonly: true } : {}),
        ...(c.agent === "claude" && c.account ? { account: c.account } : {}),
      });
      made.push(created.id);
      state = created.state;
    }
    let groupId: string | undefined;
    if (made.length > 1) {
      // 단계마다 한 칸씩 모두 묶는다(MAX_SESSIONS = 묶음 최대 수).
      groupId = `g${Date.now().toString(36)}w`;
      const group: SessionGroup = { id: groupId, projectId: o.projectId, name: cut(o.name, 60), members: [...made] };
      const current = (await api.appState()).state;
      state = await api.setGroups([...(current.groups ?? []), group]);
    }
    await api.runStart(groupId ? `g:${groupId}` : `s:${made[0]}`, o.workflow.id, o.projectId, made, o.lessonsOn, ...(o.owners ? [o.owners] : []));
    return { state: state!, sessionIds: made, groupId };
  } catch (e) {
    const left: string[] = [];
    for (const id of made) await api.deleteSession(id).catch(() => left.push(id));
    if (left.length) throw new Error(`${e instanceof Error ? e.message : String(e)} — 만든 세션 ${left.length}개를 지우지 못했어요(사이드바에서 직접 지워 주세요)`);
    throw e;
  }
}
