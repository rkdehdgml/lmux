import { useEffect, useMemo, useRef, useState } from "react";
import { api } from "./api";
import type { SessionRecord, StoredState, WfEnv, WfNode, WorkflowRun } from "./api";
import { attentionItems } from "./AttentionList";
import type { RunState, SessionHookState } from "./model";
import SetObsidian from "./SetObsidian";
import { HomeWorkflows } from "./HomeWorkflows";
import type { Page } from "./screen";
import { WorkflowGraph } from "./WorkflowGraph";
import { agoText, combos, gst, nextStep, workflowTurns } from "./workflow";
import { josa } from "./josa";

type Props = {
  /** 왼쪽 메뉴에서 고른 화면. */
  screen: Page;
  state: StoredState;
  runs: Record<string, RunState>;
  hooks: Record<string, SessionHookState>;
  stalls: Record<string, number>;
  workflowRuns: WorkflowRun[];
  /** 새 워크플로의 기본 실행 환경. */
  newEnv?: WfEnv;
  /** 설정의 "워크플로 사용". 꺼져 있으면 시작하는 방법 대신 켜는 곳을 알린다. */
  workflowEnabled?: boolean;
  /** 홈을 열 때 한 번 부른다(App이 목록을 다시 읽는다. `lmux-runs` 구독은 App이 한다). */
  onReload: () => void;
  /** 옵시디언에 저장하지 않은 글이 있는지 알린다. App은 있으면 터미널로 가도 지우지 않고 숨겨 둔다. */
  onDirtyChange: (dirty: boolean) => void;
  /** 저장하지 않은 글을 두고 가려던 화면. 있으면 버릴지 묻는다. */
  leaving?: Page;
  /** 물음의 답. 참이면 버리고 이동, 거짓이면 계속 편집. */
  onLeave: (discard: boolean) => void;
  /** 닫혀 있지만 저장하지 않은 글 때문에 남겨 둔 상태. */
  hidden?: boolean;
  /** "확인 필요"에서 고른 Run: 홈에서 그 카드를 보이고 테두리로 표시한다. */
  focusRun?: { key: string; tick: number };
  /** 그 묶음·세션의 터미널로 간다. */
  onOpenTerminal: (run: WorkflowRun) => void;
};

const LABEL: Record<Page, string> = { home: "홈", wf: "워크플로", ob: "옵시디언" };

/** 터미널 위를 덮는 화면(홈·워크플로·옵시디언). 홈은 진행 상황만 보인다: 카드는 상태와, 사람이 누를 때만 다음 단계를 보내는 버튼을 보인다(자동 전송 없음). 1분마다 시각을 새로 그린다. */
export function HomeView({ screen, state, runs, hooks, stalls, workflowRuns, newEnv, workflowEnabled = true, onReload, onOpenTerminal, onDirtyChange, leaving, onLeave, hidden = false, focusRun }: Props) {
  const [now, setNow] = useState(() => Date.now());
  const [confirmKey, setConfirmKey] = useState<string>();
  const [removeError, setRemoveError] = useState("");
  const [obDirty, setObDirty] = useState(false);
  const root = useRef<HTMLElement>(null);
  const toShow = useRef<string>(undefined);
  useEffect(() => {
    if (!focusRun) return;
    toShow.current = focusRun.key;
  }, [focusRun]);
  useEffect(() => {
    // 홈이 그려진 뒤에야 카드가 있다.
    if (screen !== "home" || !toShow.current) return;
    [...(root.current?.querySelectorAll<HTMLElement>("[data-run]") ?? [])].find((c) => c.dataset.run === toShow.current)?.scrollIntoView?.({ block: "nearest" });
    toShow.current = undefined;
  }, [focusRun, screen]);
  useEffect(() => { onDirtyChange(obDirty); }, [obDirty, onDirtyChange]);
  useEffect(() => {
    if (!obDirty) return;
    const warn = (e: BeforeUnloadEvent) => e.preventDefault();
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [obDirty]);
  // 물음이 뜨면 글을 잃지 않는 쪽 단추에 초점을 둔다.
  const keep = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (leaving) keep.current?.focus();
  }, [leaving]);
  useEffect(() => {
    onReload();
    const timer = window.setInterval(() => setNow(Date.now()), 60_000);
    return () => window.clearInterval(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  useEffect(() => setNow(Date.now()), [workflowRuns]);
  const waiting = useMemo(
    () => new Set(attentionItems(state.sessions, runs, hooks, stalls).filter((a) => a.kind === "waiting").map((a) => a.session.id)),
    [state.sessions, runs, hooks, stalls],
  );
  const nameOf = (run: WorkflowRun): string => {
    if (run.key.startsWith("g:")) return state.groups?.find((g) => g.id === run.key.slice(2))?.name ?? "(없는 묶음)";
    return state.sessions.find((s: SessionRecord) => s.id === run.key.slice(2))?.name ?? "(없는 세션)";
  };
  /** 워크플로 구성원은 Run의 sessions다(사용자가 묶음에서 뺀 세션도 구성원이다). 묶음 Run은 묶음이 사라지면 null. */
  const liveSessions = (run: WorkflowRun): string[] | null => {
    if (run.key.startsWith("g:") && !state.groups?.some((x) => x.id === run.key.slice(2))) return null;
    return run.sessions.filter((id) => state.sessions.some((s: SessionRecord) => s.id === id));
  };
  /** "다음 단계 보내기"·"확인 후 다음으로" 등의 결과 문구(카드별). 그 회차에서만 보인다. */
  const [stepMsg, setStepMsg] = useState<Record<string, { ok: boolean; text: string; round: number; last?: boolean }>>({});
  const [stepBusy, setStepBusy] = useState<string>();
  /** `userStep`이 있으면 "지금 단계"와 따로 확인할 수 있는 그 사용자 단계를 기록한다. */
  const sendNext = async (run: WorkflowRun, live: string[] | null, userStep?: { no: number; node: WfNode }) => {
    const next = nextStep(run);
    const ns = next && userStep ? { ...next, ...userStep } : next;
    if (!ns || stepBusy) return;
    const say = (ok: boolean, text: string) => setStepMsg((m) => ({ ...m, [run.key]: { ok, text, round: run.round } }));
    setStepBusy(run.key);
    try {
      if (ns.node.agent === "user") {
        await api.runConfirm(run.key, ns.no, run.round);
        say(true, `${ns.no}단계 '${ns.node.title}'${josa(ns.node.title, "을", "를")} 확인 완료로 기록했어요`);
      } else {
        if (!ns.sessionId || !live?.includes(ns.sessionId)) throw new Error("담당 세션을 찾을 수 없어요(묶음이 바뀌었거나 세션이 지워졌어요)");
        // 대상 세션·본문은 백엔드가 현재 Run 상태로 다시 계산한다(화면은 키·단계 번호만 보낸다)
        await api.wfSend(run.key, ns.no, run.round);
        say(true, `세션 [${ns.session}]에 ${ns.no}단계 시작을 보냈어요`);
      }
      onReload();
    } catch (e) {
      say(false, `보내지 못했어요: ${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setStepBusy(undefined);
    }
  };
  /** 회차 한도로 멈춘 진행을 푼다. 한 번 더 반복이면 되돌아갈 단계의 세션에 시작을 이어서 보낸다. */
  const release = async (run: WorkflowRun, more: boolean) => {
    if (stepBusy) return;
    // 되돌리는 단계가 여럿 남은 채 넘어갔으면 그 안내는 다 끝난 카드에 맞지 않는다.
    const last = !more && new Set(run.workflow.edges.filter((e) => e.loop && run.nodeState[e.from] !== "done").map((e) => e.from)).size <= 1;
    const say = (ok: boolean, text: string, round = run.round) => setStepMsg((m) => ({ ...m, [run.key]: { ok, text, round, last } }));
    setStepBusy(run.key);
    try {
      const out = await api.runRelease(run.key, run.round, more);
      say(true, more ? `${out.round}회차를 시작했어요` : out.message, out.round);
      if (out.no !== null) {
        await api.wfSend(run.key, out.no, out.round).then(
          () => say(true, `${out.round}회차를 시작하고 ${out.no}단계 세션에 알렸어요`, out.round),
          (e: unknown) => say(false, `${out.round}회차를 시작했지만 세션에 알리지 못했어요: ${e instanceof Error ? e.message : String(e)}`, out.round),
        );
      }
    } catch (e) {
      say(false, `풀지 못했어요: ${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setStepBusy(undefined);
      onReload();
    }
  };
  const remove = async (key: string) => {
    setRemoveError("");
    try {
      await api.runRemove(key); // 세션은 지우지 않고 진행 기록만 지운다
      setConfirmKey(undefined);
      onReload();
    } catch (e) {
      setRemoveError(String(e));
    }
  };
  return (
    <section ref={root} className="home-view" aria-label={LABEL[screen]} style={hidden ? { display: "none" } : undefined}>
      {leaving && (
        <div className="dialog-error leave-ask" role="alertdialog" aria-label="이탈 확인">
          <span>{`저장하지 않은 변경이 있어요. 버리고 ${LABEL[leaving]} 화면으로 갈까요?`}</span>
          <button type="button" className="btn" onClick={() => onLeave(true)}>버리고 이동</button>
          <button ref={keep} type="button" className="btn" onClick={() => { toShow.current = undefined; onLeave(false); }}>계속 편집</button>
        </div>
      )}
      {screen === "wf" && <>
        <h3>워크플로 <span className="dim">· 저장된 흐름 만들기와 고치기</span></h3>
        <HomeWorkflows newEnv={newEnv} />
      </>}
      {screen === "ob" && <SetObsidian onDirtyChange={setObDirty} />}
      {screen === "home" && <>
      <h3>홈 <span className="dim">· 지금 진행 중인 일</span></h3>
      {workflowRuns.length === 0 && <p className="dim">진행 중인 워크플로가 없어요. {workflowEnabled ? "워크플로 화면에서 만든 뒤 새 세션 창에서 고르면 시작돼요." : "설정의 워크플로에서 꺼 두었어요."}</p>}
      {workflowRuns.map((run) => {
        const w = run.workflow;
        const live = liveSessions(run);
        const st = gst(run, (live ?? []).some((id) => waiting.has(id)));
        // 지난 회차의 문구, 멈춘 카드에서는 멈추기 전의 성공 문구를 다시 보이지 않는다.
        const said = stepMsg[run.key];
        const msg = said?.round === run.round && !(run.hold && said.ok) ? said : undefined;
        const note = msg && <span className={msg.ok ? "dim" : "warn"} role="status">{msg.text}</span>;
        return (
          <div className={`home-card${focusRun?.key === run.key ? " hit" : ""}`} key={run.key} data-run={run.key}>
            <div className="home-card-head">
              <b>{w.name}</b>
              <span className="dim">
                {nameOf(run)} · {w.env}
              </span>
              <span className={`wf-chip ${st.tone}`}>{st.label}</span>
              {st.round > 1 && <span className="wf-chip loop">{`${st.round}회차 / 최대 ${w.maxRounds}`}</span>}
              {st.bad > 0 && <span className="wf-chip bad">{`순서 불일치 ${st.bad}`}</span>}
              <span className="dim home-ago">마지막 보고 {agoText(run.lastReportAt, now)}</span>
              {!!live?.length && <button className="link-btn" onClick={() => onOpenTerminal(run)}>터미널 ›</button>}
              {confirmKey === run.key ? (
                <>
                  <span className="dim">진행 기록만 지워요(세션은 그대로). 지울까요?</span>
                  <button className="link-btn" onClick={() => remove(run.key)}>지우기</button>
                  <button className="link-btn" onClick={() => setConfirmKey(undefined)}>취소</button>
                </>
              ) : (
                <button className="link-btn" onClick={() => { setRemoveError(""); setConfirmKey(run.key); }}>진행 기록 지우기</button>
              )}
            </div>
            {confirmKey === run.key && removeError && <div className="dim" role="alert">지우지 못했어요: {removeError}</div>}
            {live === null && <div className="dim">묶음이 해체됐어요. 진행 기록을 지워 주세요</div>}
            {(live ?? []).some((id) => runs[id]?.error) && (
              <div className="dim">세션이 시작되지 않았을 수 있어요. 기록을 지우고 다시 시작해 보세요</div>
            )}
            <div className="home-graph">
              <WorkflowGraph run={run} />
            </div>
            <div className="dim">
              완료 {st.done}/{st.total}
              {st.names ? ` · 진행 중: ${st.names}` : ""}
            </div>
            {run.hold && (
              <div className="home-next" data-testid="hold">
                <span>{`최대 ${w.maxRounds}회차까지 반복하고 멈췄어요. 결과를 보고 골라 주세요.`}</span>
                <button type="button" className="btn" disabled={stepBusy === run.key || live === null} onClick={() => void release(run, true)}>한 번 더 반복</button>
                <button type="button" className="btn" disabled={stepBusy === run.key} onClick={() => void release(run, false)}>이대로 넘어가기</button>
                {note}
              </div>
            )}
            {(() => {
              const ns = nextStep(run);
              // 다 끝난 카드에는 "이대로 넘어가기"의 결과만 남긴다(지난 "보냈어요" 문구는 뺀다).
              if (!ns) return note && msg.last ? <div className="home-next">{note}</div> : null;
              const multi = combos(w).length > 1;
              const user = ns.node.agent === "user";
              return (
                <div className="home-next" data-testid="next-step">
                  <span>
                    지금 {ns.no}단계 · {ns.node.title}
                    {!user && multi && ns.session ? ` · 세션 [${ns.session}]` : ""}
                  </span>
                  {user || ns.hasPred || run.round > 1 ? (
                    <button
                      className="btn"
                      disabled={stepBusy === run.key || (!user && live === null) || ns.missing.length > 0}
                      title={ns.missing.length ? `먼저 끝나야 할 단계 ${ns.missing.join(", ")}이(가) 아직이에요` : undefined}
                      onClick={() => void sendNext(run, live)}
                    >
                      {user ? "확인 후 다음으로" : "다음 단계 보내기"}
                    </button>
                  ) : (
                    <span className="dim">{multi && ns.session ? `세션 [${ns.session}]` : "세션"} 터미널에 요청을 입력하세요</span>
                  )}
                  {ns.missing.length > 0 && <span className="dim">먼저 끝나야 할 단계 {ns.missing.join(", ")}이(가) 아직이에요</span>}
                  {workflowTurns([run]).filter((t) => t.nodeId && t.nodeId !== ns.node.id).map((t) => {
                    const no = w.nodes.findIndex((n) => n.id === t.nodeId) + 1;
                    const node = w.nodes[no - 1];
                    return (
                      <button key={node.id} className="btn" disabled={stepBusy === run.key} onClick={() => void sendNext(run, live, { no, node })}>
                        {`${no}단계 '${node.title}' 확인 완료`}
                      </button>
                    );
                  })}
                  {note}
                </div>
              );
            })()}
          </div>
        );
      })}
      <p className="tip">
        ※ 진행 상태는 에이전트가 <code>lmuxctl step</code>으로 알려 준 값이에요. 알리지 않으면 마지막 보고 상태로 남고, 오래되면 "마지막 보고" 시각으로 알아볼 수 있어요.
      </p>
      </>}
    </section>
  );
}
