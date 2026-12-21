import { useCallback, useEffect, useRef, useState } from "react";
import { api, type AppSettings, DEFAULT_SETTINGS } from "./api";
import { applyTheme } from "./theme";
import { setTerminalPrefs } from "./terminalPrefs";
import SetShells from "./SetShells";
import SetNotify from "./SetNotify";
import SetLook from "./SetLook";
import SetPerf from "./SetPerf";
import SetKeys from "./SetKeys";
import SetMobile from "./SetMobile";
import SetSkills from "./SetSkills";
import SetAbout from "./SetAbout";
import SetWorkflow from "./SetWorkflow";

type Props = {
  onClose: () => void;
  shells?: { id: string; name: string }[];
  initialTab?: Tab;
  /** 저장에 성공하면 저장한 설정을 알린다(App이 워크플로 사용 여부를 따라가도록). */
  onSaved?: (s: AppSettings) => void;
};

export type Tab = "shells" | "notify" | "look" | "perf" | "keys" | "mobile" | "skills" | "workflow" | "about";

const NAV_ITEMS: { id: Tab; label: string }[] = [
  { id: "shells", label: "셸 프로필" },
  { id: "notify", label: "알림" },
  { id: "look", label: "화면" },
  { id: "perf", label: "성능" },
  { id: "keys", label: "단축키" },
  { id: "mobile", label: "모바일 · 휴대폰" },
  { id: "skills", label: "스킬" },
  { id: "workflow", label: "워크플로" },
  { id: "about", label: "정보 · 업데이트" },
];

export default function SettingsPanel({ onClose, shells = [], initialTab, onSaved }: Props) {
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [activeTab, setActiveTab] = useState<Tab>(initialTab ?? "shells");
  const [saving, setSaving] = useState(false);
  // 저장한 설정을 읽어 오기 전에 저장하면 기본값이 저장한 설정을 덮어쓴다.
  const [ready, setReady] = useState(false);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState<string>();
  const loaded = useRef(false);
  // 설정을 읽어 오는 동안 사용자가 바꾼 값(읽어 온 값이 덮어쓰지 않게 얹는다).
  const pending = useRef<Partial<AppSettings>>({});
  const savedTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  useEffect(() => {
    if (loaded.current) return;
    loaded.current = true;
    api
      .getSettings()
      .then((s) => {
        setSettings({ ...s, ...pending.current });
        setReady(true);
      })
      .catch((e) => setError(`설정을 불러오지 못해 저장할 수 없어요: ${e}`));
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") { e.preventDefault(); onClose(); }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [onClose]);

  useEffect(() => () => clearTimeout(savedTimer.current), []);

  const patch = useCallback((update: Partial<AppSettings>) => {
    pending.current = { ...pending.current, ...update };
    setSettings((s) => ({ ...s, ...update }));
  }, []);

  const handleSave = async () => {
    setSaved(false);
    setSaving(true);
    setError(undefined);
    try {
      await api.saveSettings(settings);
      applyTheme(settings.theme);
      onSaved?.(settings);
      setTerminalPrefs(settings); // 열려 있는 터미널의 글꼴·크기·커서가 바로 바뀐다
      clearTimeout(savedTimer.current);
      setSaved(true);
      savedTimer.current = setTimeout(() => setSaved(false), 2000);
    } catch (e) {
      setError(String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="settings-overlay" role="dialog" aria-label="설정">
      <div className="settings-panel">
        {/* Left nav */}
        <nav className="settings-nav" aria-label="설정 항목">
          <div style={{ fontSize: 14, fontWeight: 700, padding: "4px 12px 14px", color: "var(--text)" }}>
            설정
          </div>
          {NAV_ITEMS.map((item) => (
            <button
              key={item.id}
              className={`settings-nav-item${activeTab === item.id ? " active" : ""}`}
              onClick={() => setActiveTab(item.id)}
            >
              {item.label}
            </button>
          ))}
          <div style={{ flex: 1 }} />
          <button
            className={`btn primary${saved ? " saved-ok" : ""}`}
            style={{ marginTop: 12 }}
            onClick={handleSave}
            disabled={saving || !ready}
          >
            {saving ? "저장 중…" : saved ? "저장됨 ✓" : "저장"}
          </button>
          {error && (
            <div role="alert" style={{ fontSize: 12, color: "var(--error)", padding: "6px 4px" }}>
              {error}
            </div>
          )}
        </nav>

        {/* Right content */}
        <div className="settings-content">
          <button
            className="btn"
            style={{
              position: "absolute",
              top: 12,
              right: 12,
              background: "transparent",
              padding: "6px 8px",
              fontSize: 18,
              lineHeight: 1,
              color: "var(--muted)",
            }}
            onClick={onClose}
            aria-label="닫기"
          >
            ✕
          </button>

          {activeTab === "shells" && (
            <SetShells shells={shells} />
          )}
          {activeTab === "notify" && (
            <SetNotify settings={settings} onChange={patch} />
          )}
          {activeTab === "look" && (
            <SetLook settings={settings} onChange={patch} />
          )}
          {activeTab === "perf" && (
            <SetPerf settings={settings} onChange={patch} />
          )}
          {activeTab === "keys" && <SetKeys />}
          {activeTab === "mobile" && <SetMobile />}
          {activeTab === "skills" && <SetSkills />}
          {activeTab === "workflow" && <SetWorkflow settings={settings} onChange={patch} />}
          {activeTab === "about" && <SetAbout />}
        </div>
      </div>
    </div>
  );
}
