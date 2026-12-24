import { useState } from "react";
import type { AppSettings } from "./api";
import { UpdateHead } from "./UpdateHead";

type Props = {
  settings: AppSettings;
  onChange: (patch: Partial<AppSettings>) => void;
};

const REPO = "https://github.com/rkdehdgml/lmux";
/** 눌러서 여는 것처럼 보이지 않게 주소를 그대로 보여 주고 복사 단추를 둔다. */
const LINKS = {
  repo: REPO,
  changes: `${REPO}/releases`,
  issues: `${REPO}/issues`,
} as const;

function LinkRow({ label, url }: { label: string; url: string }) {
  const [result, setResult] = useState<"ok" | "fail">();
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(url);
      setResult("ok");
    } catch {
      setResult("fail");
    }
  };
  return (
    <div className="settings-item">
      <span style={{ flex: 1 }}>{label}</span>
      <span className="mono about-url">{url.replace("https://", "")}</span>
      <button type="button" className="btn" aria-label={`${label} 주소 복사`} onClick={() => void copy()}>
        {result === "ok" ? "복사됨 ✓" : "주소 복사"}
      </button>
      {result === "fail" && <span role="alert" className="about-fail">복사하지 못했어요. 주소를 직접 선택해 주세요.</span>}
    </div>
  );
}

function Switch({ on, label, onChange }: { on: boolean; label: string; onChange: (on: boolean) => void }) {
  return (
    <button type="button" className={`settings-sw${on ? " on" : ""}`} role="switch" aria-checked={on} aria-label={label} onClick={() => onChange(!on)}>
      <span />
    </button>
  );
}

export default function SetAbout({ settings, onChange }: Props) {
  // 옛 저장 파일에는 없던 설정이라 비어 있으면 켬으로 본다.
  const auto = settings.autoUpdate !== false;
  const defer = settings.deferUpdate !== false;
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 22 }}>
      {/* Header card */}
      <div style={{ display: "flex", alignItems: "center", gap: 18, background: "var(--surface)", borderRadius: 14, padding: 22, flexWrap: "wrap" }}>
        <span style={{ width: 56, height: 56, borderRadius: 15, background: "#2F6FE4", display: "flex", alignItems: "center", justifyContent: "center", flexShrink: 0 }}>
          <svg viewBox="0 0 24 24" aria-hidden="true" style={{ width: 28, height: 28, fill: "none", stroke: "#fff", strokeWidth: 1.8, strokeLinecap: "round", strokeLinejoin: "round" }}>
            <rect x={3} y={3} width={8} height={8} rx={2} />
            <rect x={13} y={3} width={8} height={8} rx={2} />
            <rect x={3} y={13} width={8} height={8} rx={2} />
            <rect x={13} y={13} width={8} height={8} rx={2} />
          </svg>
        </span>
        <div style={{ flex: 1, minWidth: 200 }}>
          <h2 style={{ margin: 0, fontSize: 22, fontWeight: 700 }}>Lmux</h2>
          <div style={{ fontSize: 13, color: "var(--muted)", marginTop: 3 }}>
            가벼운 AI 에이전트 멀티플렉서 · <span className="mono">v{__APP_VERSION__}</span>
          </div>
        </div>
        <UpdateHead auto={auto} />
      </div>

      {/* 업데이트 */}
      <section>
        <h3 style={{ margin: "0 0 8px", fontSize: 14, fontWeight: 600, color: "var(--text)" }}>업데이트</h3>
        <div className="settings-card">
          <div className="settings-item">
            <span style={{ flex: 1 }}>자동으로 내려받고 다음 실행 때 설치</span>
            <Switch on={auto} label="자동 업데이트" onChange={(autoUpdate) => onChange({ autoUpdate })} />
          </div>
          <div className="settings-item" style={{ opacity: 0.5 }}>
            <span style={{ flex: 1 }}>
              업데이트 채널
              <br />
              <span style={{ fontSize: 12, color: "var(--dim)" }}>베타는 새 기능을 먼저 받지만 불안정할 수 있어요</span>
            </span>
            <div aria-label="채널 (다음 버전)" style={{ display: "flex", gap: 2, background: "var(--bg)", borderRadius: 8, padding: 3 }}>
              <button disabled className="btn" style={{ padding: "5px 12px", background: "var(--control)" }}>안정</button>
              <button disabled className="btn" style={{ padding: "5px 12px", background: "transparent", color: "var(--muted)" }}>베타</button>
            </div>
          </div>
          <div className="settings-item">
            <span style={{ flex: 1 }}>에이전트가 일하는 중에는 설치 미루기</span>
            <Switch on={defer} label="작업 중 설치 미루기" onChange={(deferUpdate) => onChange({ deferUpdate })} />
          </div>
          <LinkRow label="변경 기록" url={LINKS.changes} />
        </div>
      </section>

      {/* 오픈소스 */}
      <section>
        <h3 style={{ margin: "0 0 8px", fontSize: 14, fontWeight: 600, color: "var(--text)" }}>오픈소스</h3>
        <div className="settings-card">
          <LinkRow label="저장소" url={LINKS.repo} />
          <div className="settings-item">
            <span style={{ flex: 1 }}>라이선스</span>
            <span style={{ color: "var(--muted)" }}>MIT</span>
          </div>
          <div className="settings-item">
            <span style={{ flex: 1 }}>사용한 오픈소스</span>
            <span style={{ fontSize: 13, color: "var(--muted)" }}>Tauri, React, xterm.js 등</span>
          </div>
          <LinkRow label="버그 신고 · 기능 제안" url={LINKS.issues} />
        </div>
      </section>

    </div>
  );
}
