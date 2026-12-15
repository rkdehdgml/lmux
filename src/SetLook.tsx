import type { AppSettings } from "./api";
import { DEFAULT_FONT, FONTS, fontStack } from "./fonts";
import { PINK_TERM } from "./theme";

const clampTo = (value: number, min: number, max: number, fallback: number) =>
  Number.isFinite(value) ? Math.min(max, Math.max(min, value)) : fallback;

type Props = {
  settings: AppSettings;
  onChange: (patch: Partial<AppSettings>) => void;
};

const CURSOR_OPTS: { value: string; label: string }[] = [
  { value: "block", label: "블록" },
  { value: "underline", label: "밑줄" },
  { value: "bar", label: "세로줄" },
];
const ACCENT_COLORS = [
  { value: "blue", hex: "#2F6FE4", label: "파랑" },
  { value: "purple", hex: "#7C5CE0", label: "보라" },
  { value: "green", hex: "#1E9E73", label: "초록" },
  { value: "orange", hex: "#C8563F", label: "주황" },
];

export default function SetLook({ settings, onChange }: Props) {
  const pinkTerm = settings.theme === "pink";
  const preview = pinkTerm
    ? { ...PINK_TERM, background: PINK_TERM.background!, foreground: PINK_TERM.foreground!, green: PINK_TERM.green!, brightBlack: PINK_TERM.brightBlack! }
    : { background: "#0B0D10", foreground: "#D5D9E0", green: "#4CC79A", brightBlack: "#8A93A5" };
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 22 }}>
      <div>
        <h2 style={{ margin: 0, fontSize: 18, fontWeight: 700 }}>화면</h2>
        <p style={{ margin: "4px 0 0", fontSize: 13, color: "var(--muted)" }}>
          테마, 글꼴, 패널에 보일 정보를 정해요.
        </p>
      </div>

      {/* 테마 */}
      <section>
        <h3 style={{ margin: "0 0 8px", fontSize: 14, fontWeight: 600, color: "var(--text)" }}>테마</h3>
        <div role="radiogroup" aria-label="테마" style={{ display: "grid", gridTemplateColumns: "repeat(4,minmax(0,1fr))", gap: 10 }}>
          {[
            { value: "dark", label: "다크" },
            { value: "light", label: "라이트" },
            { value: "system", label: "Windows 설정 따라가기" },
            { value: "pink", label: "핑크" },
          ].map((t) => (
            <button
              key={t.value}
              role="radio"
              aria-checked={settings.theme === t.value}
              onClick={() => onChange({ theme: t.value })}
              style={{
                display: "flex", flexDirection: "column", gap: 8, padding: 10, borderRadius: 12,
                background: "var(--surface)", cursor: "pointer", fontSize: 13, border: 0,
                color: "var(--text)", fontFamily: "inherit", textAlign: "left",
                boxShadow: settings.theme === t.value ? "inset 0 0 0 2px var(--accent)" : undefined,
              }}
            >
              <span style={{
                display: "flex", height: 72, borderRadius: 8, padding: 8, gap: 6,
                background: t.value === "light" ? "#F4F5F7" : t.value === "pink" ? "#FFF1F5" : "#0E1014",
              }}>
                {t.value !== "system" && <>
                  <span style={{ width: "30%", background: t.value === "light" ? "#FFFFFF" : t.value === "pink" ? "#FFFFFF" : "#14171D", borderRadius: 4 }} />
                  <span style={{ flex: 1, background: t.value === "light" ? "#E9EBEF" : t.value === "pink" ? "#FFD9E6" : "#0B0D10", borderRadius: 4 }} />
                </>}
              </span>
              {t.label}
            </button>
          ))}
        </div>
      </section>

      {/* 기본 */}
      <section>
        <h3 style={{ margin: "0 0 8px", fontSize: 14, fontWeight: 600, color: "var(--text)" }}>기본</h3>
        <div className="settings-card">
          <div className="settings-item">
            <span style={{ flex: 1 }}>강조색</span>
            <div aria-label="강조색 (다음 버전)" style={{ display: "flex", gap: 8 }}>
              {ACCENT_COLORS.map((c) => (
                <button
                  key={c.value}
                  disabled
                  aria-label={c.label}
                  title="다음 버전에서 추가돼요"
                  style={{
                    width: 30, height: 30, borderRadius: "50%", border: 0, cursor: "not-allowed",
                    background: c.hex, opacity: 0.5,
                  }}
                />
              ))}
            </div>
          </div>
          <div className="settings-item">
            <span style={{ flex: 1 }}>언어</span>
            <select
              className="settings-input"
              aria-label="언어"
              value={settings.language}
              onChange={(e) => onChange({ language: e.target.value })}
            >
              <option value="ko">한국어</option>
              <option value="en">English</option>
            </select>
          </div>
          <div className="settings-item">
            <span style={{ flex: 1 }}>
              밀도
              <br />
              <span style={{ fontSize: 12, color: "var(--dim)" }}>조밀하게 하면 패널 헤더와 목록 간격이 줄어요</span>
            </span>
            <div role="radiogroup" aria-label="밀도" style={{ display: "flex", gap: 2, background: "var(--bg)", borderRadius: 8, padding: 3 }}>
              {[{ value: "normal", label: "기본" }, { value: "compact", label: "조밀" }].map((d) => (
                <button
                  key={d.value}
                  className="btn"
                  role="radio"
                  aria-checked={settings.density === d.value}
                  onClick={() => onChange({ density: d.value })}
                  style={{
                    padding: "5px 12px",
                    background: settings.density === d.value ? "var(--control)" : "transparent",
                    color: settings.density === d.value ? "var(--text)" : "var(--muted)",
                  }}
                >
                  {d.label}
                </button>
              ))}
            </div>
          </div>
        </div>
      </section>

      {/* 터미널 */}
      <section>
        <h3 style={{ margin: "0 0 8px", fontSize: 14, fontWeight: 600, color: "var(--text)" }}>터미널</h3>
        <div className="settings-card">
          <div className="settings-item">
            <span style={{ flex: 1 }}>글꼴</span>
            <select
              className="settings-input"
              aria-label="글꼴"
              value={FONTS.some((f) => f.name === settings.terminalFont) ? settings.terminalFont : DEFAULT_FONT}
              onChange={(e) => onChange({ terminalFont: e.target.value })}
            >
              {FONTS.map((f) => (
                <option key={f.name} value={f.name} style={{ fontFamily: fontStack(f.name) }}>
                  {f.name}{f.slug || f.family ? "" : " (Windows에 있을 때)"}
                </option>
              ))}
            </select>
          </div>
          <div className="settings-item">
            <span style={{ flex: 1 }}>크기 · 줄 간격</span>
            <input
              className="settings-input mono"
              style={{ width: 60 }}
              type="number"
              min={8} max={24}
              value={settings.terminalFontSize}
              onChange={(e) => onChange({ terminalFontSize: Number(e.target.value) })}
              onBlur={(e) => {
                // 바뀐 값만 알린다(포커스만 지나간 칸이 읽어 오는 중의 임시 기본값을 변경으로 남기지 않게).
                const next = Math.round(clampTo(Number(e.target.value), 8, 24, 13));
                if (next !== settings.terminalFontSize) onChange({ terminalFontSize: next });
              }}
              aria-label="크기"
            />
            <span style={{ color: "var(--dim)" }}>px</span>
            <input
              className="settings-input mono"
              style={{ width: 60 }}
              type="number"
              min={1.0} max={3.0} step={0.1}
              value={settings.terminalLineHeight}
              onChange={(e) => onChange({ terminalLineHeight: Number(e.target.value) })}
              onBlur={(e) => {
                const next = clampTo(Number(e.target.value), 1, 3, 1.25);
                if (next !== settings.terminalLineHeight) onChange({ terminalLineHeight: next });
              }}
              aria-label="줄 간격"
            />
          </div>
          <div className="settings-item" style={{ display: "block" }}>
            <div
              className="mono"
              style={{
                background: preview.background, borderRadius: 9, padding: "12px 14px",
                fontFamily: fontStack(settings.terminalFont),
                fontSize: settings.terminalFontSize, lineHeight: settings.terminalLineHeight,
                color: preview.foreground, whiteSpace: "pre-wrap",
              }}
            >
              <span style={{ color: preview.green }}>⏺</span>{" "}Update(apply.jsp){"\n"}
              <span style={{ color: preview.brightBlack }}>  ⎿  Updated apply.jsp with 8 additions</span>{"\n"}
              ⏺ 미리보기: 한글과 English가 섞여도 줄이 맞아요.
            </div>
          </div>
          <div className="settings-item">
            <span style={{ flex: 1 }}>커서 모양</span>
            <select
              className="settings-input"
              aria-label="커서"
              value={settings.cursorShape}
              onChange={(e) => onChange({ cursorShape: e.target.value })}
            >
              {CURSOR_OPTS.map((o) => <option key={o.value} value={o.value}>{o.label}</option>)}
            </select>
          </div>
        </div>
      </section>
    </div>
  );
}
