import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { AGENTS, type Agent, api, type ClaudeSwitchInfo, type Created, type Shell, type StoredState, type Workflow } from "./api";
import { Dialog } from "./Dialog";
import { type Hit, MAX_GROUP, groupOf } from "./groups";
import { KIND_NAMES } from "./KindBadge";
import { type RunState, runningIn } from "./model";
import { accountChoices, defaultLabel, optionLabel } from "./sessionAccounts";
import { combos, comboLabel, ENV_LABEL, planText, sessionPlan, shellForEnv, nodeSub } from "./workflow";
import { type Launched, launchWorkflow } from "./workflowLaunch";
import { josa } from "./josa";

type Props = {
  state: StoredState;
  runs: Record<string, RunState>;
  shells: Shell[];
  shellsComplete: boolean;
  projectId?: string;
  onClose: () => void;
  /** `hit`: 새 세션을 넣을 묶음 자리(고르지 않았으면 없음). */
  onCreated: (created: Created, hit?: Hit) => void;
  /** 워크플로로 시작했을 때(세션·묶음·Run을 모두 만든 뒤). */
  onWorkflowStarted?: (launched: Launched) => void;
  /** 설정에서 워크플로를 끄면 false(선택을 숨긴다). 기본 true. */
  workflowEnabled?: boolean;
};

export function NewSession({ state, runs, shells, onClose, onCreated, onWorkflowStarted, workflowEnabled = true, ...props }: Props) {
  const find = (id?: string) => state.projects.find((p) => p.id === id) ?? state.projects[0];
  const initial = find(props.projectId);
  const [projectId, setProjectId] = useState(initial.id);
  const [name, setName] = useState("");
  const [shell, setShell] = useState(initial.defaultShell);
  const [agent, setAgent] = useState<Agent>(initial.defaultAgent);
  const [command, setCommand] = useState("");
  const [account, setAccount] = useState("");
  const [bundle, setBundle] = useState("");
  const [infos, setInfos] = useState<ClaudeSwitchInfo[]>([]);
  useEffect(() => {
    // 계정 목록을 못 읽으면 선택을 숨길 뿐 세션 만들기는 막지 않는다. 창을 연 채 계정이 바뀌면 다시 읽고, 늦게 온 옛 응답은 버린다.
    let latest = 0;
    const load = () => {
      const mine = ++latest;
      api.claudeSwitchList().then((list) => mine === latest && setInfos(list), () => {});
    };
    load();
    const off = listen<void>("claude-switch-changed", load);
    return () => void off.then((f) => f());
  }, []);
  const [workflows, setWorkflows] = useState<Workflow[]>([]);
  const [wfId, setWfId] = useState("");
  const [lessonsOn, setLessonsOn] = useState(true);
  const [lessonCount, setLessonCount] = useState(0);
  useEffect(() => {
    // 목록을 못 읽으면 워크플로 선택만 숨긴다.
    if (!workflowEnabled) {
      setWorkflows([]);
      setWfId("");
      return;
    }
    let alive = true;
    api.workflowList().then((l) => alive && Array.isArray(l) && setWorkflows(l), () => {});
    return () => { alive = false; };
  }, [workflowEnabled]);
  const choices = accountChoices(infos, shell);
  const picked = choices.options.includes(account) ? account : "";
  const project = find(projectId);
  const wf = workflowEnabled ? workflows.find((w) => w.id === wfId) : undefined;
  const wfCombos = wf ? combos(wf) : [];
  const plan = sessionPlan(wfCombos.length);
  useEffect(() => {
    if (!wf) return;
    let alive = true;
    api.lessonsList(project.name).then(
      (l) => alive && Array.isArray(l) && setLessonCount(l.filter((x) => x.approved).length),
      () => alive && setLessonCount(0),
    );
    return () => { alive = false; };
  }, [wf, project.name]);
  // 작업 폴더가 따로인 세션(worktree)끼리는 같은 파일을 건드리지 않는다.
  const others = project.worktree ? [] : runningIn(state, runs, projectId).filter((s) => !s.worktreePath);
  // 묶음 선택지: 이 프로젝트의 자리가 남은 묶음에 넣기, 또는 묶이지 않은 세션과 새 묶음 만들기.
  const groups = state.groups ?? [];
  const bundles = [
    ...groups
      .filter((g) => g.projectId === projectId && g.members.length < MAX_GROUP)
      .map((g) => ({ key: `g:${g.id}`, label: `${g.name}에 넣기 (${g.members.length + 1}분할)`, hit: { kind: "group", group: g.id } as Hit })),
    ...state.sessions
      .filter((s) => s.projectId === projectId && !groupOf(groups, s.id))
      .map((s) => ({ key: `s:${s.id}`, label: `"${s.name}"${josa(s.name, "과", "와")} 새 묶음 만들기`, hit: { kind: "session", id: s.id } as Hit })),
  ];
  const bundleHit = bundles.find((b) => b.key === bundle)?.hit;
  // WSL 확인이 실패할 수 있으므로 목록에 없어도 저장한 기본 셸을 다른 셸로 바꾸지 않는다.
  const missing = props.shellsComplete && !shells.some((s) => s.id === shell);

  return (
    <Dialog
      title="새 세션"
      description="프로젝트에서 셸이나 에이전트를 새로 열어요"
      submit={wf ? "워크플로 시작" : "세션 열기"}
      onClose={onClose}
      onSubmit={async () => {
        if (wf) {
          if (plan === "none" || plan === "blocked") throw new Error(planText(wfCombos.length));
          const wfShell = shellForEnv(wf.env, shells, project.defaultShell);
          if (!wfShell) throw new Error(`${ENV_LABEL[wf.env]} 셸을 찾지 못했어요${props.shellsComplete ? "" : "(WSL 배포판을 확인하는 중일 수 있어요)"}`);
          const launched = await launchWorkflow({
            workflow: wf,
            projectId,
            name: name.trim() || wf.name,
            shell: wfShell,
            lessonsOn: lessonsOn && lessonCount > 0,
          });
          onWorkflowStarted?.(launched);
          return;
        }
        onCreated(
          await api.createSession({
            projectId,
            name,
            shell,
            agent,
            customCommand: command,
            prompt: "",
            ...(agent === "claude" && picked ? { account: picked } : {}),
          }),
          bundleHit,
        );
      }}
    >
      <div className="field">
        <label htmlFor="ns-project">프로젝트</label>
        <select
          id="ns-project"
          className="input"
          value={projectId}
          onChange={(e) => {
            const next = find(e.target.value);
            setProjectId(next.id);
            setShell(next.defaultShell);
            setAgent(next.defaultAgent);
            setBundle(""); // 묶음 선택지는 프로젝트마다 다르다
          }}
        >
          {state.projects.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name} · {KIND_NAMES[p.kind].badge} · {p.path}
            </option>
          ))}
        </select>
        <span className="hint dim">
          {project.worktree ? "이 세션만의 작업 폴더(worktree)를 새로 만들어 작업해요 · 원본 " : "프로젝트 폴더에서 바로 작업해요 · "}
          <span className="mono">{project.path}</span>
        </span>
      </div>
      {workflowEnabled && workflows.length > 0 && (
        <div className="field">
          <label htmlFor="ns-wf">워크플로 <span className="wf-tag new">새로</span></label>
          <select id="ns-wf" className="input" value={wfId} onChange={(e) => setWfId(e.target.value)}>
            <option value="">없음 (지금처럼 자유롭게)</option>
            {workflows.map((w) => (
              <option key={w.id} value={w.id}>{w.name} · {w.nodes.length}단계</option>
            ))}
          </select>
        </div>
      )}
      <div className="field">
        <label htmlFor="ns-name">{wf ? "묶음(세션) 이름" : "세션 이름"}</label>
        <input
          id="ns-name"
          className="input"
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder="비워 두면 번호로 이름을 붙여요"
          autoComplete="off"
          data-autofocus
        />
      </div>
      {wf && (
        <div className="field" data-testid="wf-preview">
          <label>선택한 워크플로 미리보기 · 환경 {wf.env}</label>
          <span className="hint dim">{wfCombos.length > 1 ? "세션이 뜨면 [번호]가 1인 세션 터미널에 요청을 입력하세요" : "세션이 뜨면 그 터미널에 요청을 입력하세요"}</span>
          {wf.nodes.map((n, i) => (
            <div className="wf-rule" key={n.id}>{i + 1} {n.title} — {nodeSub(n)}</div>
          ))}
          <p className={`hint ${plan === "blocked" || plan === "none" ? "warn" : "dim"}`} role="status">
            <b>{planText(wfCombos.length)}</b>
            {wfCombos.map((c, i) => <span key={i}><br />· [{i + 1}] {comboLabel(c)}</span>)}
            <br />에이전트 단계마다 세션 1개예요. 사용자 확인 단계는 세션이 필요 없어요.
            {plan === "blocked" && <><br />왼쪽 워크플로 화면에서 에이전트 단계를 8개 이하로 줄여야 시작할 수 있어요.</>}
          </p>
          {lessonCount > 0 && (
            <label className="wf-ck">
              <input type="checkbox" checked={lessonsOn} onChange={(e) => setLessonsOn(e.target.checked)} /> 이 프로젝트의 확인된 실수 기록 {lessonCount}건을 시작할 때 전달
            </label>
          )}
        </div>
      )}
      {!wf && (
      <fieldset className="field">
        <legend>셸</legend>
        <div className="segments">
          {shells.map((s) => (
            <label key={s.id} className={`segment ${s.id === shell ? "on" : ""}`}>
              <input type="radio" name="shell" checked={s.id === shell} onChange={() => setShell(s.id)} />
              {s.name}
            </label>
          ))}
        </div>
        {!props.shellsComplete && <span className="hint dim">WSL 배포판을 확인하는 중이에요</span>}
        {shell.startsWith("wsl:") && (
          <span className="hint dim">
            WSL은 tmux로 열려 Lmux를 닫아도 세션이 남아요(WSL에 tmux·socat 필요). 화면 분할은 세션을 2개 이상 만든 뒤 위쪽 분할 단추(Ctrl+F6)로 하세요
          </span>
        )}
        {missing && (
          <span className="hint dim">
            저장한 셸({shell})을 지금은 찾지 못했어요. 다른 셸을 고르거나 그대로 열어 보세요
          </span>
        )}
      </fieldset>
      )}
      {!wf && (
      <div className="field">
        <label htmlFor="ns-agent">에이전트</label>
        <select
          id="ns-agent"
          className="input"
          value={agent}
          onChange={(e) => setAgent(e.target.value as Agent)}
        >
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
      </div>
      )}
      {!wf && agent === "claude" && choices.hasOther && (
        <div className="field">
          <label htmlFor="ns-account">계정</label>
          <select id="ns-account" className="input" value={picked} onChange={(e) => setAccount(e.target.value)}>
            <option value="">{defaultLabel(choices.current)}</option>
            {choices.options.map((e) => (
              <option key={e} value={e}>
                {optionLabel(e, choices.current)}
              </option>
            ))}
          </select>
        </div>
      )}
      {!wf && bundles.length > 0 && (
        <div className="field">
          <label htmlFor="ns-bundle">묶음</label>
          <select id="ns-bundle" className="input" value={bundleHit ? bundle : ""} onChange={(e) => setBundle(e.target.value)}>
            <option value="">묶지 않음</option>
            {bundles.map((b) => (
              <option key={b.key} value={b.key}>
                {b.label}
              </option>
            ))}
          </select>
          <span className="hint dim">묶은 세션은 함께 분할 화면으로 열려요(최대 {MAX_GROUP}개)</span>
        </div>
      )}
      {others.length > 0 && (
        <p className="warning" role="status">
          이 폴더에서 이미 "{others[0].name}" 세션이 실행 중이에요
          {others.length > 1 && ` (외 ${others.length - 1}개)`}. 같은 파일을 함께 고치지 않게 주의하세요.
        </p>
      )}
    </Dialog>
  );
}
