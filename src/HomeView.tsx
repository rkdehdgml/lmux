import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "./api";
import type { SessionRecord, StoredState, WfNode, WorkflowRun } from "./api";
import { attentionItems } from "./AttentionList";
import type { RunState, SessionHookState } from "./model";
import SetObsidian from "./SetObsidian";
import { HomeWorkflows } from "./HomeWorkflows";
import { WorkflowGraph } from "./WorkflowGraph";
import { agoText, combos, gst, nextStep, workflowTurns } from "./workflow";

type Props = {
  state: StoredState;
  runs: Record<string, RunState>;
  hooks: Record<string, SessionHookState>;
  stalls: Record<string, number>;
  workflowRuns: WorkflowRun[];
  /** 설정의 워크플로 사용 여부. false면 '워크플로'·'옵시디언' 메뉴를 숨긴다(진행 기록은 그대로 둔다). */
  workflowEnabled?: boolean;
  /** 홈을 열 때 한 번 부른다(App이 목록을 다시 읽는다. `lmux-runs` 구독은 App이 한다). */
  onReload: () => void;
  /** 옵시디언에 저장하지 않은 글이 있는지 알린다. App은 있으면 홈을 닫아도 지우지 않고 숨겨 둔다. */
  onDirtyChange?: (dirty: boolean) => void;
  /** 닫혀 있지만 저장하지 않은 글 때문에 남겨 둔 상태. */
  hidden?: boolean;
  /** "확인 필요"에서 고른 Run: 진행 탭에서 그 카드를 보이고 테두리로 표시한다. */
  focusRun?: { key: string; tick: number };
  /** 그 묶음·세션의 터미널로 간다. */
  onOpenTerminal: (run: WorkflowRun) => void;
};

type Tab = "run" | "wf" | "ob";
const TABS: { id: Tab; label: string }[] = [
  { id: "run", label: "진행" },
  { id: "wf", label: "워크플로" },
  { id: "ob", label: "옵시디언" },
];

/** 홈: 메뉴(진행·워크플로·옵시디언). '진행' 카드는 상태와, 사람이 누를 때만 다음 단계를 보내는 버튼을 보인다(자동 전송 없음). 1분마다 시각을 새로 그린다. */
export function HomeView({ state, runs, hooks, stalls, workflowRuns, workflowEnabled = true, onReload, onOpenTerminal, onDirtyChange, hidden = false, focusRun }: Props) {
  const [now, setNow] = useState(() => Date.now());
  const [confirmKey, setConfirmKey] = useState<string>();
  const [removeError, setRemoveError] = useState("");
  const [picked, setPicked] = useState<Tab>("run");
  const [obDirty, setObDirty] = useState(false);
  // 설정에서 워크플로를 꺼도 저장하지 않은 노트가 있으면 저장하거나 버릴 때까지 메뉴와 편집기를 남긴다.
  const menus = workflowEnabled || obDirty;
  const tab: Tab = menus ? picked : "run";
  const [goTab, setGoTab] = useState<Tab>();
  const onObDirty = useCallback((d: boolean) => { setObDirty(d); onDirtyChange?.(d); }, [onDirtyChange]);
  const pickTab = (t: Tab) => (obDirty && t !== tab ? setGoTab(t) : setPicked(t));
  const root = useRef<HTMLElement>(null);
  const toShow = useRef<string>(undefined);
  useEffect(() => {
    if (!focusRun) return;
    toShow.current = focusRun.key;
    pickTab("run"); // 저장하지 않은 노트가 있으면 이동 확인부터 묻는다
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [focusRun]);
  useEffect(() => {
    // 진행 탭이 그려진 뒤에야 카드가 있다.
    if (tab !== "run" || !toShow.current) return;
    [...(root.current?.querySelectorAll<HTMLElement>("[data-run]") ?? [])].find((c) => c.dataset.run === toShow.current)?.scrollIntoView?.({ block: "nearest" });
    toShow.current = undefined;
  }, [focusRun, tab]);
  useEffect(() => {
    if (!obDirty) return;
    const warn = (e: BeforeUnloadEvent) => e.preventDefault();
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [obDirty]);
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
  /** "다음 단계 보내기"·"확인 후 다음으로"의 결과 문구(카드별). */
  const [stepMsg, setStepMsg] = useState<Record<string, { ok: boolean; text: string }>>({});
  const [stepBusy, setStepBusy] = useState<string>();
  /** `userStep`이 있으면 "지금 단계"와 따로 확인할 수 있는 그 사용자 단계를 기록한다. */
  const sendNext = async (run: WorkflowRun, live: string[] | null, userStep?: { no: number; node: WfNode }) => {
    const next = nextStep(run);
    const ns = next && userStep ? { ...next, ...userStep } : next;
    if (!ns || stepBusy) return;
    const say = (ok: boolean, text: string) => setStepMsg((m) => ({ ...m, [run.key]: { ok, text } }));
    setStepBusy(run.key);
    try {
      if (ns.node.agent === "user") {
        await api.runConfirm(run.key, ns.no, run.round);
        say(true, `${ns.no}단계 '${ns.node.title}'을 확인 완료로 기록했어요`);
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
    <section ref={root} className="home-view" aria-label="홈" style={hidden ? { display: "none" } : undefined}>
      <h3>
        홈 {tab === "run" && <span className="dim">· 지금 진행 중인 일</span>}
      </h3>
      {menus && (
        <div className="home-tabs" role="tablist" aria-label="홈 메뉴">
          {TABS.map((t) => (
            <button key={t.id} type="button" role="tab" className="home-tab" aria-selected={tab === t.id} onClick={() => pickTab(t.id)}>
              {t.label}
            </button>
          ))}
        </div>
      )}
      {goTab && (
        <div className="dialog-error" role="alertdialog" aria-label="이탈 확인">
          저장하지 않은 변경이 있어요. 버리고 이동할까요?{" "}
          <button type="button" className="btn" onClick={() => { setPicked(goTab); setGoTab(undefined); }}>버리고 이동</button>{" "}
          <button type="button" className="btn" onClick={() => { toShow.current = undefined; setGoTab(undefined); }}>계속 편집</button>
        </div>
      )}
      {tab === "wf" && <HomeWorkflows />}
      {tab === "ob" && <SetObsidian onDirtyChange={onObDirty} />}
      {tab === "run" && <>
      {workflowRuns.length === 0 && <p className="dim">진행 중인 워크플로가 없어요.</p>}
      {workflowRuns.map((run) => {
        const w = run.workflow;
        const live = liveSessions(run);
        const st = gst(run, (live ?? []).some((id) => waiting.has(id)));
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
              <button className="link-btn" onClick={() => onOpenTerminal(run)}>
                터미널 ›
              </button>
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
            {(() => {
              const ns = nextStep(run);
              if (!ns) return null;
              const multi = combos(w).length > 1;
              const user = ns.node.agent === "user";
              const msg = stepMsg[run.key];
              return (
                <div className="home-next" data-testid="next-step">
                  <span>
                    지금 {ns.no}단계 · {ns.node.title}
                    {!user && multi && ns.session ? ` · 세션 [${ns.session}]` : ""}
                  </span>
                  {user || ns.hasPred ? (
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
                  {msg && <span className={msg.ok ? "dim" : "warn"} role="status">{msg.text}</span>}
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
