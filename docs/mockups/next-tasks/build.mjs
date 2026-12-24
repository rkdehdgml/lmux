// 시안 만들기: node docs/mockups/next-tasks/build.mjs → index.html (실제 앱의 스타일 파일을 불러온다)
import { writeFileSync } from "node:fs";
const svg = (d) => `<svg class="icon" viewBox="0 0 24 24"><path d="${d}"/></svg>`;
const I = {
  mode: svg("M12 3l7 3v5.5c0 4.4-3 7.6-7 9.5-4-1.900-7-5.100-7-9.500V6zM9 12l2.200 2.200L15.200 10"), chat: svg("M5 5h14a1.5 1.5 0 0 1 1.5 1.5v9A1.5 1.5 0 0 1 19 17h-7l-4.5 3.5V17H5a1.5 1.5 0 0 1-1.5-1.5v-9A1.5 1.5 0 0 1 5 5z"),
  folder: svg("M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"), send: svg("M12 19V5M6 11l6-6 6 6"), close: svg("M6 6l12 12M18 6L6 18"),
  chev: `<svg class="icon chev" viewBox="0 0 24 24"><path d="M9 6l6 6-6 6"/></svg>`,
};
const C = { 설계자: "#8db4ff", 구현이: "#5fc698", 검토자: "#e79bd0", 문서지기: "#f2b54a" };
const av = (n, small = true) => `<span class="chat-av${small ? " small" : ""}" style="background:${C[n]}">${n[0]}</span>`;
const card = (n, on) => `<label class="chat-card"><input type="checkbox" ${on ? "checked" : ""}>${av(n)}<b>${n}</b></label>`;
const member = (n, sub, lead) => `<div class="chat-member">${av(n, false)}<div class="grow"><b>${n}</b> ${lead ? '<span class="chat-tag">대표</span>' : ""}<div class="hint dim">${sub}</div></div><button class="btn">설정</button><button class="btn ghost icon-btn">${I.close}</button></div>`;
const item = (t, d, on) => `<button aria-checked="${!!on}"><b>${t}</b><small>${d}</small></button>`;
const tools = (mode, auto, open) => `<div class="chat-box"><textarea rows="1" placeholder="장바구니 개선에 메시지 쓰기"></textarea><div class="chat-tools">
<button class="chat-chip">@ 봇 부르기</button><button class="chat-chip pickable">${I.chat}<span>대화: 자유롭게</span>${I.chev}</button>
<div class="chat-mode"><button class="chat-chip pickable${auto ? " auto" : ""}" aria-expanded="${!!open}">${I.mode}<span>모드: ${mode}</span>${I.chev}</button>${open ? `<div class="chat-menu"><p class="chat-menu-head"><b>작업 모드</b> Shift+Tab으로 바꾸기</p>${item("봇 설정대로", "봇마다 정해 둔 권한을 써요.", 1)}${item("물어보기", "고치거나 실행하기 전에 매번 물어봐요.")}${item("수정 자동", "작업 폴더 안의 파일은 바로 고치고, 명령은 물어봐요.")}${item("계획", "고치거나 실행하지 않고 계획만 답해요.")}${item("자동", "묻지 않고 고치고 실행해요. Claude가 위험하다고 본 일만 막거나 물어봐요.")}</div>` : ""}</div>
<span class="chat-chip still">${I.folder}web-portal</span><button class="chat-send">${I.send}</button></div></div>`;
const part = (n, title, note, body) => `<section class="mk"><h2>${n}. ${title}</h2><p class="muted">${note}</p>${body}</section>`;
const board = (theme) => `<div class="board" data-theme="${theme}">
${part(1, "새 대화방: 대표를 따로 고르기", "봇을 고르는 것과 대표를 정하는 것을 나눴어요.", `<div class="dialog mk-dialog"><div class="dialog-head"><div><h2>새 대화방</h2></div></div><div class="dialog-body">
<div class="field"><label>방 이름</label><input class="input" value="장바구니 개선"></div>
<fieldset class="field"><legend>함께할 봇</legend><div class="chat-picks">${card("설계자", 1)}${card("구현이", 1)}${card("검토자", 1)}${card("문서지기")}</div></fieldset>
<div class="field"><label>대표 봇</label><select class="input"><option>설계자</option></select><span class="hint dim">아무도 부르지 않은 글에는 대표가 답해요.</span></div>
<div class="field"><label>대화 방식</label><select class="input"><option>부르면 답하기</option></select></div></div><div class="dialog-foot"><button class="btn">취소</button><button class="btn primary">만들기</button></div></div>`)}
${part(2, "봇 탭: 대표 변경 버튼", "봇마다 붙던 “대표로”를 없애고 위에 한 줄로 모았어요. 누르면 고르는 목록이 나와요.", `<div class="chat-panel mk-panel"><div class="chat-tab-body">
<div class="chat-lead">${av("설계자")}<div class="grow"><small>대표 봇</small><b>설계자</b></div><div class="chat-mode"><button class="btn" aria-expanded="true">대표 변경${I.chev}</button><div class="chat-menu down">${item("설계자", "Claude Code", 1)}${item("구현이", "Claude Code")}${item("검토자", "Codex")}</div></div></div>
${member("설계자", "Claude Code, 읽기만", 1)}${member("구현이", "Claude Code, 물어보고 하기")}${member("검토자", "Codex, 읽기만")}<button class="btn chat-wide">봇 초대</button><p class="hint dim">아무도 부르지 않은 글에는 대표가 답해요.</p></div></div>`)}
${part(3, "작업 모드 버튼", "이름과 ▾를 붙여 고를 수 있다는 것을 알려요. 자동은 색이 달라져요.", `<div class="mk-chat menu">${tools("봇 설정대로", 0, 1)}</div><div class="mk-chat">${tools("자동", 1)}</div>`)}
${part(4, "허락 카드에서 모드로 가기", "“매번 묻지 않게 하기”는 모드 목록만 열어요. 누른다고 바로 자동이 되지는 않아요.", `<div class="mk-chat"><div class="chat-ask">명령을 실행해도 될까요?<pre>npm test</pre><div class="chat-choices"><button class="btn primary">이번만 허용</button><button class="btn">거절</button><button class="btn ghost">매번 묻지 않게 하기</button></div></div></div>`)}
</div>`;
writeFileSync(new URL("./index.html", import.meta.url), `<!doctype html><html lang="ko"><meta charset="utf-8"><title>대표 봇·작업 모드 시안</title>
<link rel="stylesheet" href="../../../node_modules/@fontsource-variable/noto-sans-kr/index.css"><link rel="stylesheet" href="../../../src/styles.css"><link rel="stylesheet" href="../../../src/shell.css"><link rel="stylesheet" href="../../../src/chat/chat.css">
<style>html,body{height:auto;overflow:visible}body{display:block;margin:0}
.board{display:grid;grid-template-columns:1fr 1fr;gap:30px 40px;padding:32px;background:var(--bg);color:var(--text);font:14px/1.5 var(--ui)}
.mk h2{margin:0;font-size:17px}.mk>p{margin:3px 0 14px}.mk-dialog{position:static;display:block;width:auto;max-width:520px;margin:0}.mk-dialog h2{font-size:16px}
.mk-panel{width:360px;min-height:380px}.mk-chat{max-width:640px;container:chat/inline-size}.mk-chat.menu{padding-top:375px}.mk-chat+.mk-chat{margin-top:16px}
/* 앱에 넣을 새 스타일 */
.chev{transform:rotate(90deg)}.chat-chip .chev,.chat-lead .chev{width:12px;height:12px}
.chat-chip.pickable{border:1px solid var(--handle);color:var(--text)}.chat-chip.auto{border-color:var(--waiting);background:var(--waitbg);color:var(--waiting)}
.chat-menu .chat-menu-head{margin:0;padding:6px 10px 7px;color:var(--muted);font-size:12.5px}.chat-menu-head b{display:inline;margin-right:6px;color:var(--text);font-weight:600}
.chat-menu.down{left:auto;right:0;top:calc(100% + 6px);bottom:auto;width:220px}
.chat-lead{display:flex;align-items:center;gap:10px;padding:9px 11px;border:1px solid var(--line);border-radius:11px;background:var(--surface)}.chat-lead small,.chat-lead b{display:block}.chat-lead small{color:var(--muted);font-size:12px}.chat-lead b{font-weight:600}</style>
${board("dark")}${board("pink")}</html>`);
