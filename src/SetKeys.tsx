import { useState } from "react";
import { SHORTCUTS, type ShortcutRow } from "./keys";

/** 설명·키에 검색어가 들어 있는 것만(대소문자 무시). */
function matches(row: ShortcutRow, query: string): boolean {
  const q = query.trim().toLowerCase();
  return !q || [row.label, ...row.keys].some((t) => t.toLowerCase().includes(q));
}

export default function SetKeys() {
  const [query, setQuery] = useState("");
  const rows = SHORTCUTS.filter((r) => matches(r, query));
  const sections = [...new Set(rows.map((r) => r.section))].map((title) => ({
    title,
    rows: rows.filter((r) => r.section === title),
  }));
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 20 }}>
      <div style={{ display: "flex", alignItems: "flex-end", gap: 10, flexWrap: "wrap" }}>
        <div style={{ flex: 1 }}>
          <h2 style={{ margin: 0, fontSize: 18, fontWeight: 700 }}>단축키</h2>
          <p style={{ margin: "4px 0 0", fontSize: 13, color: "var(--muted)" }}>
            터미널 안에서는 Ctrl+C 같은 셸 단축키가 먼저예요. 겹치면 표시해 드려요.
          </p>
        </div>
      </div>

      <input
        placeholder="동작이나 키로 찾기 (예: 분할, Ctrl+K)"
        aria-label="단축키 검색"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        style={{
          fontFamily: "inherit", fontSize: 13.5, background: "var(--surface)", border: 0,
          borderRadius: 10, color: "var(--text)", padding: "12px 14px", outline: "none",
        }}
      />

      {sections.length === 0 && <p style={{ margin: 0, fontSize: 13, color: "var(--muted)" }}>맞는 단축키가 없어요</p>}
      {sections.map((sec) => (
        <section key={sec.title}>
          <h3 style={{ margin: "0 0 8px", fontSize: 14, fontWeight: 600, color: "var(--text)" }}>{sec.title}</h3>
          <div className="settings-card" style={{ padding: "0 20px" }}>
            {sec.rows.map((row, i) => (
              <div
                key={row.label}
                style={{
                  display: "flex", alignItems: "center", gap: 12,
                  padding: row.note ? "11px 20px" : "11px 0",
                  borderTop: i > 0 ? "1px solid var(--surface-2)" : undefined, fontSize: 13.5,
                  background: row.note ? "color-mix(in srgb, var(--waiting) 18%, var(--surface))" : undefined,
                  margin: row.note ? "0 -20px" : undefined,
                } as React.CSSProperties}
              >
                <span style={{ flex: 1 }}>
                  {row.label}
                  {row.note && (
                    <>
                      <br />
                      <span style={{ fontSize: 12, color: "var(--waiting)" }}>{row.note}</span>
                    </>
                  )}
                </span>
                {row.keys.map((k) => (
                  <kbd
                    key={k}
                    className="mono"
                    style={{
                      fontSize: 12, background: "var(--control)", borderRadius: 6,
                      padding: "3px 8px", boxShadow: "inset 0 -1px 0 #0E1014",
                    }}
                  >
                    {k}
                  </kbd>
                ))}
              </div>
            ))}
          </div>
        </section>
      ))}
    </div>
  );
}
