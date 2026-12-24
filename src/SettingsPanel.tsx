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
import useEsc from "./useEsc";
import "./overlay.css";

type Props = {
  onClose: () => void;
  shells?: { id: string; name: string }[];
  initialTab?: Tab;
  /** 저장에 성공하면 저장한 설정을 알린다(App이 워크플로 사용 여부를 따라가도록). */
  onSaved?: (s: AppSettings) => void;
};

export type Tab = "shells" | "notify" | "look" | "perf" | "keys" | "mobile" | "skills" | "workflow" | "about";

const NAV_GROUPS: { title: string; items: { id: Tab; label: string }[] }[] = [
  {
    title: "보기",
    items: [
      { id: "look", label: "화면" },
      { id: "keys", label: "단축키" },
    ],
  },
  {
    title: "세션",
    items: [
      { id: "shells", label: "셸 프로필" },
      { id: "notify", label: "알림" },
      { id: "workflow", label: "워크플로" },
      { id: "skills", label: "스킬" },
    ],
  },
  {
    title: "앱",
    items: [
      { id: "perf", label: "성능" },
      { id: "mobile", label: "모바일 · 휴대폰" },
      { id: "about", label: "정보 · 업데이트" },
    ],
  },
];

/** 통합 찾기(Ctrl+K)에도 같은 탭을 보인다. */
export const SETTINGS_TABS = NAV_GROUPS.flatMap((g) => g.items);

export default function SettingsPanel({ onClose, shells = [], initialTab, onSaved }: Props) {
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [activeTab, setActiveTab] = useState<Tab>(initialTab ?? "shells");
  const [saving, setSaving] = useState(false);
  // 저장한 설정을 읽어 오기 전에 저장하면 기본값이 저장한 설정을 덮어쓴다.
  const [ready, setReady] = useState(false);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState<string>();
  // 마지막으로 읽었거나 저장한 값. 이것과 다를 때만 저장 줄을 보이고 닫기 전에 묻는다.
  const [stored, setStored] = useState<AppSettings>();
  const [leaving, setLeaving] = useState(false);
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
        setStored(s);
        setSettings({ ...s, ...pending.current });
        setReady(true);
      })
      .catch((e) => setError(`설정을 불러오지 못해 저장할 수 없어요: ${e}`));
  }, []);

  useEffect(() => () => clearTimeout(savedTimer.current), []);

  const patch = useCallback((update: Partial<AppSettings>) => {
    pending.current = { ...pending.current, ...update };
    setSettings((s) => ({ ...s, ...update }));
  }, []);

  // 아직 읽지 못했으면(느리거나 실패) 사용자가 건드린 값이 있는지로 본다. 그때는 저장할 수 없어 버릴지만 묻는다.
  const dirty = ready ? JSON.stringify(settings) !== JSON.stringify(stored) : Object.keys(pending.current).length > 0;
  const latest = useRef(settings);
  latest.current = settings;

  // Esc·✕가 함께 쓰는 닫기.
  const close = () => {
    if (saving) return; // 저장 결과를 보고 나서 바뀐 값이 남았는지 다시 판단한다
    if (dirty) setLeaving(true);
    else onClose();
  };
  useEsc(() => (leaving ? setLeaving(false) : close()));

  const handleSave = async () => {
    setSaved(false);
    setSaving(true);
    setError(undefined);
    try {
      await api.saveSettings(settings);
      setStored(settings);
      applyTheme(settings.theme);
      onSaved?.(settings);
      setTerminalPrefs(settings); // 열려 있는 터미널의 글꼴·크기·커서가 바로 바뀐다
      clearTimeout(savedTimer.current);
      setSaved(true);
      savedTimer.current = setTimeout(() => setSaved(false), 2000);
      return true;
    } catch (e) {
      setError(String(e));
      return false;
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="settings-overlay" data-overlay role="dialog" aria-label="설정">
      <div className="settings-panel">
        {/* Left nav */}
        <nav className="settings-nav" aria-label="설정 항목">
          <div style={{ fontSize: 14, fontWeight: 700, padding: "4px 12px 14px", color: "var(--text)" }}>
            설정
          </div>
          {NAV_GROUPS.map((group) => (
            <div className="settings-nav-group" role="group" aria-label={group.title} key={group.title}>
              <div className="settings-nav-title muted">{group.title}</div>
              {group.items.map((item) => (
                <button
                  key={item.id}
                  className={`settings-nav-item${activeTab === item.id ? " active" : ""}`}
                  onClick={() => setActiveTab(item.id)}
                >
                  {item.label}
                </button>
              ))}
            </div>
          ))}
          {error && (
            <div role="alert" style={{ fontSize: 12, color: "var(--error)", padding: "6px 4px" }}>
              {error}
            </div>
          )}
        </nav>

        {/* Right content */}
        <div className="settings-main">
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
            onClick={close}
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
          {activeTab === "about" && <SetAbout settings={settings} onChange={patch} />}
        </div>
        {leaving ? (
          <div className="settings-savebar" role="alertdialog" aria-label="저장하지 않은 변경">
            <span>저장하지 않은 변경이 있어요. 어떻게 할까요?</span>
            <button className="btn" autoFocus onClick={() => setLeaving(false)}>
              계속 편집
            </button>
            <button className="btn" disabled={saving} onClick={onClose}>
              버리고 닫기
            </button>
            <button
              className="btn primary"
              disabled={saving || !ready}
              onClick={async () => {
                // 저장하는 동안 또 바꾼 값이 있으면 닫지 않는다.
                if ((await handleSave()) && latest.current === settings) onClose();
                else setLeaving(false);
              }}
            >
              저장하고 닫기
            </button>
          </div>
        ) : (
          ready && (dirty || saving || saved) && (
            <div className="settings-savebar" role="status">
              <span>{dirty ? "저장하지 않은 변경이 있어요." : ""}</span>
              <button className={`btn primary${saved ? " saved-ok" : ""}`} onClick={handleSave} disabled={saving}>
                {saving ? "저장 중…" : saved && !dirty ? "저장됨 ✓" : "저장"}
              </button>
            </div>
          )
        )}
        </div>
      </div>
    </div>
  );
}
