import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, type AppSettings, type CodexSwitchInfo } from "./api";

export const scopeLabel = (scope: string) => (scope.startsWith("wsl:") ? `WSL · ${scope.slice(4)}` : "Windows");

export type SwitchKind = "claude" | "codex";

/** 종류별 차이(이름·명령·저장 항목). 나머지 화면은 같다. */
const KINDS = {
  claude: {
    name: "Claude",
    list: () => api.claudeSwitchList(),
    register: (scope: string) => api.claudeSwitchRegister(scope),
    request: (scope: string, id: string, now?: boolean) =>
      now ? api.claudeSwitchRequest(scope, id, true) : api.claudeSwitchRequest(scope, id),
    cancel: (scope: string) => api.claudeSwitchCancel(scope),
    changed: "claude-switch-changed",
    resume: "--resume",
    login: (
      <>
        이 세션에서 <code>/login</code>으로
      </>
    ),
    autoKey: "autoSwitchClaude",
  },
  codex: {
    name: "Codex",
    list: () => api.codexSwitchList(),
    register: (scope: string) => api.codexSwitchRegister(scope),
    request: (scope: string, id: string, now?: boolean) =>
      now ? api.codexSwitchRequest(scope, id, true) : api.codexSwitchRequest(scope, id),
    cancel: (scope: string) => api.codexSwitchCancel(scope),
    changed: "codex-switch-changed",
    resume: "codex resume",
    login: (
      <>
        그 위치의 터미널에서 <code>codex login</code>으로
      </>
    ),
    autoKey: "autoSwitchCodex",
  },
} as const;

/** 자동 전환에서 잠시 뺀 계정의 저장 키(백엔드 `paused_key`와 같아야 한다). */
export const pausedKey = (kind: SwitchKind, scope: string, id: string) => `${kind}|${scope}|${id.toLowerCase()}`;

/** 저장을 한 줄로 세운다(빠르게 두 번 누르면 같은 이전 값에서 계산한 저장이 서로 덮지 않게). */
let saving: Promise<unknown> = Promise.resolve();

/** 설정 한 부분만 바꿔 저장한다. `patch`는 저장 직전에 다시 읽은 설정으로 계산한다(다른 화면이 바꾼 값을 덮지 않게). */
function saveSettings(patch: Partial<AppSettings> | ((now: AppSettings) => Partial<AppSettings>)): Promise<AppSettings> {
  const job = saving.then(async () => {
    const now = await api.getSettings();
    const next = { ...now, ...(typeof patch === "function" ? patch(now) : patch) };
    await api.saveSettings(next);
    return next;
  });
  saving = job.catch(() => undefined);
  return job;
}

/** 계정 전환. 예약하면 모든 대화가 끝난 때 자동으로 바뀌고 같은 대화로 다시 열린다. */
export function AccountSwitch({ kind, onNotice }: { kind: SwitchKind; onNotice: (message: string) => void }) {
  const k = KINDS[kind];
  const [infos, setInfos] = useState<(Omit<CodexSwitchInfo, "blocked" | "labels"> & Partial<Pick<CodexSwitchInfo, "blocked" | "labels">>)[]>([]);
  const [asked, setAsked] = useState("");
  const [asking, setAsking] = useState<{ scope: string; email: string } | null>(null); // email: 계정 키
  const [busy, setBusy] = useState(false);
  const [nowScope, setNowScope] = useState<string | null>(null); // "지금 바로 전환"을 누른 뒤 응답이 올 때까지
  const [auto, setAuto] = useState(false);
  const [paused, setPaused] = useState<string[]>([]);

  // 늦게 도착한 옛 응답이 최신 화면을 덮지 않게 마지막 요청의 응답만 반영한다.
  const seq = useRef(0);
  const load = useCallback(() => {
    const mine = ++seq.current;
    k.list().then(
      (list) => mine === seq.current && setInfos(list),
      (e) => onNotice(String(e)),
    );
  }, [k, onNotice]);

  useEffect(() => {
    load();
    // 세션이 시작·종료되면 세션 수가 바뀐다.
    const offs = [k.changed, "session-spawned", "session-exit"].map((e) => listen<unknown>(e, load));
    return () => offs.forEach((off) => void off.then((f) => f()));
  }, [k, load]);

  useEffect(() => {
    api.getSettings().then(
      (s) => {
        setAuto(!!s[k.autoKey]);
        setPaused(s.autoSwitchPaused ?? []);
      },
      () => {},
    );
  }, [k]);

  // 대기·전환 중에는 2초마다, 평소에는 5초마다 새로 읽어 세션 수를 맞춘다(화면에서 연 세션은 따로 알리지 않는다).
  const active = infos.some((i) => i.pending || i.switching);
  useEffect(() => {
    const t = setInterval(load, active ? 2000 : 5000);
    return () => clearInterval(t);
  }, [active, load]);

  const run = async (job: () => Promise<unknown>, done?: string | ((r: unknown) => string)) => {
    setBusy(true);
    try {
      const r = await job();
      if (done) onNotice(typeof done === "function" ? done(r) : done);
    } catch (e) {
      onNotice(String(e));
    } finally {
      setBusy(false);
      load();
    }
  };

  const toggleAuto = (on: boolean) =>
    void saveSettings({ [k.autoKey]: on }).then(
      (s) => setAuto(!!s[k.autoKey]),
      (e) => onNotice(`설정을 저장하지 못했어요: ${e}`),
    );

  const togglePaused = (key: string) =>
    void saveSettings((s) => {
      const now = s.autoSwitchPaused ?? [];
      return { autoSwitchPaused: now.includes(key) ? now.filter((p) => p !== key) : [...now, key] };
    }).then(
      (s) => setPaused(s.autoSwitchPaused ?? []),
      (e) => onNotice(`설정을 저장하지 못했어요: ${e}`),
    );

  // 로그아웃해 현재 계정이 없어도 보관·예약이 있으면 보여 준다(예약 취소·복구를 할 수 있게).
  const shown = infos.filter((i) => i.current || i.saved.length > 0 || i.pending || i.blocked);
  if (shown.length === 0) return null;
  return (
    <section className="acc-switch" aria-label={`${k.name} 계정 전환`}>
      <h2 className="acc-switch-title">{k.name} 계정 전환</h2>
      <label className="acc-switch-auto">
        <input type="checkbox" checked={auto} onChange={(e) => toggleAuto(e.target.checked)} />
        한도 도달 시 자동 전환
        <span className="muted">
          {" "}
          — 현재 계정의 5시간·주간 사용률이 100%가 되면 사용률이 낮은 보관 계정으로 전환을 예약해요(대화가 모두 쉬면 바뀜, 같은 한도
          창에서는 한 번만).
        </span>
      </label>
      {shown.map((info) => {
        const current = info.current?.toLowerCase();
        // 화면 이름: Codex는 가린 이름, Claude는 이메일 그대로.
        const name = (id: string) => info.labels?.[id] ?? id;
        const others = info.saved.filter((e) => e.toLowerCase() !== current);
        const registered = !!info.current && others.length < info.saved.length;
        return (
          <div className="acc-switch-row" key={info.scope}>
            <div className="acc-switch-head">
              <span className="usage-platform">{scopeLabel(info.scope)}</span>
              <span className="mono">{info.current ? name(info.current) : "로그아웃됨"}</span>
              <span className="muted">
                · 기본 계정 {k.name} 세션 {info.sessions}개
                {(info.pinned ?? []).map((p) => ` · ${name(p.email)} 고정 ${p.count}개`).join("")}
                {(info.unlinked ?? 0) > 0 && ` · 화면 연결 끊김 ${info.unlinked}개(살아 있는지 미확인)`}
              </span>
            </div>
            {info.blocked ? (
              <p className="acc-hint" role="note">
                {info.blocked}
              </p>
            ) : info.switching || nowScope === info.scope ? (
              <div className="acc-switch-progress" role="status">
                <span>
                  <strong>계정 전환 중…</strong> {k.name}를 닫고 계정을 바꾼 뒤 같은 대화로 다시 열어요. 끝날 때까지 기다려 주세요.
                </span>
                <div className="acc-switch-bar" role="progressbar" aria-busy="true" aria-label="계정 전환 중">
                  <i />
                </div>
              </div>
            ) : info.pending ? (
              <div className="acc-switch-pending">
                <span>
                  <strong>{name(info.pending)}</strong> 전환 대기 중 —{" "}
                  {info.waiting > 0 ? `아직 끝나지 않은 대화 ${info.waiting}개를 기다려요. ` : "곧 전환해요. "}
                  다 끝나면 자동으로 바뀌어요. 지켜보지 않아도 되지만 Lmux를 닫으면 예약이 사라져요.
                </span>
                <div className="acc-switch-bar slim" role="progressbar" aria-busy="true" aria-label="전환 대기 중">
                  <i />
                </div>
                <button className="btn" disabled={busy} onClick={() => run(() => k.cancel(info.scope))}>
                  예약 취소
                </button>
              </div>
            ) : (
              <div className="acc-switch-actions">
                {others.map((email) => (
                  <button
                    className="btn"
                    key={email}
                    disabled={busy}
                    onClick={() => {
                      setAsked(name(email));
                      setAsking({ scope: info.scope, email });
                    }}
                  >
                    {name(email)}(으)로 전환
                  </button>
                ))}
                {registered ? (
                  <span className="muted">현재 계정 등록됨</span>
                ) : (
                  <button
                    className="btn"
                    disabled={busy}
                    onClick={() =>
                      run(() => k.register(info.scope), (r) => `${r} 계정을 ${info.scope === "default" ? "Windows" : "WSL"}에 등록했어요`)
                    }
                  >
                    현재 계정 등록
                  </button>
                )}
              </div>
            )}
            {auto && info.saved.length > 0 && (
              <div className="acc-switch-actions" aria-label="자동 전환 후보">
                <span className="muted">자동 전환 후보:</span>
                {info.saved.map((id) => {
                  const key = pausedKey(kind, info.scope, id);
                  const out = paused.includes(key);
                  return (
                    <button
                      className="btn"
                      key={id}
                      aria-pressed={out}
                      title={out ? "자동 전환 후보로 다시 넣어요" : "자동 전환 후보에서 잠시 빼요(수동 전환은 그대로 돼요)"}
                      onClick={() => togglePaused(key)}
                    >
                      {name(id)} {out ? "· 빠짐(다시 넣기)" : "· 잠시 빼기"}
                    </button>
                  );
                })}
              </div>
            )}
            {!info.blocked && !info.pending && !info.switching && others.length === 0 && (
              <p className="acc-hint muted">
                다른 계정으로 바꾸려면 ① {k.login} 바꿀 계정에 로그인 → ② 여기서 “현재 계정 등록” → ③ 원래 계정으로 다시 로그인해 “현재 계정
                등록” 순서로 한 번만 등록해 두세요. 등록한 로그인 정보는 이 PC에만 저장돼요.
              </p>
            )}
          </div>
        );
      })}
      {asking && (
        <div className="acc-switch-confirm" role="alertdialog" aria-label="계정 전환 안내">
          <strong>{asked} 계정으로 전환할까요?</strong>
          <ul>
            <li>지금 진행 중인 대화가 모두 끝나면 자동으로 전환돼요. 기다리며 지켜보지 않아도 되지만, Lmux를 닫으면 예약은 사라져요.</li>
            <li>
              전환되면 {k.name}가 같은 대화(<code>{k.resume}</code>)로 다시 열려요. 세션은 그대로 유지돼요.
            </li>
            <li>
              "지금 바로 전환"은 기다리지 않아요. 숨김 세션을 포함해 이 위치의 {k.name}가 모두 닫혔다가 다시 열리고, 작업 중인 응답은
              끊겨요.
            </li>
            <li>백그라운드 작업은 다시 열릴 때 종료돼요.</li>
            <li>같은 로그인을 쓰는 이 위치(Windows 또는 WSL)의 모든 {k.name} 세션에 적용돼요.</li>
            <li>직접 터미널에서 띄운 {k.name}는 감지하지 못해요.</li>
            <li>등록한 지 오래됐거나 다른 곳에서 로그아웃하면 전환 뒤 다시 로그인해야 할 수 있어요.</li>
          </ul>
          <div className="acc-switch-actions">
            <button
              className="btn primary"
              disabled={busy}
              onClick={() => {
                const { scope, email } = asking;
                setAsking(null);
                void run(() => k.request(scope, email));
              }}
            >
              전환 예약
            </button>
            <button
              className="btn"
              disabled={busy}
              title={`기다리지 않고 지금 모든 ${k.name}(숨김 포함)를 닫았다가 같은 대화로 다시 열어요. 작업 중인 응답은 끊겨요.`}
              onClick={() => {
                const { scope, email } = asking;
                setAsking(null);
                setNowScope(scope);
                void run(() => k.request(scope, email, true)).finally(() => setNowScope(null));
              }}
            >
              지금 바로 전환
            </button>
            <button className="btn" data-esc-cancel onClick={() => setAsking(null)}>
              취소
            </button>
          </div>
        </div>
      )}
    </section>
  );
}

/** Claude 계정 전환. */
export default function ClaudeSwitch({ onNotice }: { onNotice: (message: string) => void }) {
  return <AccountSwitch kind="claude" onNotice={onNotice} />;
}
