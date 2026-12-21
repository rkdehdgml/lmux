import { useState } from "react";
import type { AgentModel, AgentSkill, WfAgent } from "./api";

/** 모델 select: 기본(비움) · 목록 · 직접 입력. 목록에 없는 기존 값은 직접 입력 칸에 그대로 보인다. */
export function ModelSelect({ id, agent, value, models, onChange }: { id: string; agent: WfAgent; value: string; models: AgentModel[]; onChange: (v: string) => void }) {
  const [custom, setCustom] = useState(false);
  const isCustom = custom || (!!value && !models.some((m) => m.id === value));
  return (
    <>
      <select id={id} className="input" value={isCustom ? "__custom" : value} onChange={(e) => {
        if (e.target.value === "__custom") { setCustom(true); return; }
        setCustom(false);
        onChange(e.target.value);
      }}>
        <option value="">기본(비움)</option>
        {models.map((m) => <option key={m.id} value={m.id}>{m.label}</option>)}
        <option value="__custom">직접 입력…</option>
      </select>
      {isCustom && <input className="input" aria-label="모델 직접 입력" maxLength={60} placeholder="모델 이름" value={value} onChange={(e) => onChange(e.target.value.trim())} />}
      {agent === "claude" && <span className="hint dim">별칭 목록이라 실시간 조회가 아니에요.</span>}
    </>
  );
}

/** 계정 select(Claude 전용). 목록에 없는 기존 값은 '(목록에 없음)' 항목으로 유지한다. */
export function AccountSelect({ id, value, accounts, onChange }: { id: string; value: string; accounts: string[]; onChange: (v: string) => void }) {
  return (
    <select id={id} className="input" value={value} onChange={(e) => onChange(e.target.value)}>
      <option value="">기본 계정(비움)</option>
      {value && !accounts.includes(value) && <option value={value}>(목록에 없음) {value}</option>}
      {accounts.map((a) => <option key={a} value={a}>{a}</option>)}
    </select>
  );
}

/** 스킬 다중 선택(검색 + 체크박스). 목록에 없는 기존 스킬은 '목록에 없음'으로 맨 위에 유지한다. */
export function SkillPicker({ value, skills, onChange }: { value: string[]; skills: AgentSkill[]; onChange: (v: string[]) => void }) {
  const [q, setQ] = useState("");
  const known = new Set(skills.map((s) => s.name));
  const orphans = value.filter((v) => !known.has(v));
  const needle = q.trim().toLowerCase();
  const shown = skills.filter((s) => !needle || s.name.toLowerCase().includes(needle) || (s.desc ?? "").toLowerCase().includes(needle));
  const toggle = (name: string, on: boolean) => onChange(on ? [...value, name] : value.filter((v) => v !== name));
  return (
    <div className="wf-skills">
      <div className="wf-skchips" aria-label="선택한 스킬">
        {value.length === 0 && <span className="dim">선택한 스킬 없음</span>}
        {value.map((n) => (
          <button key={n} type="button" className="wf-chip" title="누르면 선택 해제" onClick={() => toggle(n, false)}>{n} ✕</button>
        ))}
      </div>
      <input className="input" aria-label="스킬 검색" placeholder={`스킬 검색 (${skills.length}개 중 ${shown.length}개)`} value={q} onChange={(e) => setQ(e.target.value)} />
      <div className="wf-skl" role="group" aria-label="스킬 목록">
        {orphans.map((n) => (
          <label key={`o-${n}`} className="wf-sk on">
            <input type="checkbox" checked onChange={() => toggle(n, false)} />
            <span><b>{n}</b> <span className="dim">(목록에 없음)</span></span>
          </label>
        ))}
        {shown.map((s) => (
          <label key={s.name} className={`wf-sk${value.includes(s.name) ? " on" : ""}`}>
            <input type="checkbox" checked={value.includes(s.name)} onChange={(e) => toggle(s.name, e.target.checked)} />
            <span><b>{s.name}</b>{s.desc && <small className="dim">{s.desc}</small>}</span>
          </label>
        ))}
        {!skills.length && !orphans.length && <span className="dim">불러온 스킬이 없어요.</span>}
        {skills.length > 0 && !shown.length && <span className="dim">검색 결과가 없어요.</span>}
      </div>
    </div>
  );
}
