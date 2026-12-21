#!/usr/bin/env bash
# 세션별 계정·계정 전환 수정 확인(docs/reviews/account-switch-ui.md A·C·D·E·G·H). 가짜 claude·가짜 로그인 사용. Git Bash에서 실행.
# 필요: agent-browser, node, 테스트 전용 앱 ID 빌드(E2E_TARGET). 사용자의 Lmux·계정은 건드리지 않는다(Windows 위치만 쓴다).
cd "$(dirname "$0")"
export OUT="${OUT:-${TMPDIR:-/tmp}/lmux-e2e}/account-fix"
rm -rf "$OUT"; mkdir -p "$OUT/data" "$OUT/pa"
[[ -n $E2E_TARGET ]] || { echo "E2E_TARGET이 필요해요(테스트 전용 앱 ID 빌드 폴더)" >&2; exit 2; }
EXE="$E2E_TARGET/release/Lmux.exe"
[[ -f $EXE ]] || { echo "실행 파일이 없어요: $EXE" >&2; exit 2; }
[[ $(cygpath -w "$EXE") == *"\AppData\Local\Lmux\\"* ]] && { echo "설치된 Lmux는 쓰지 않아요" >&2; exit 2; }
CLEAN=$(env | grep -oE '^(CLAUDE[A-Z_]*|AI_AGENT|CODEX_COMPANION[A-Z_]*|LMUX_SESSION_ID|LMUX_CLI)' | sed 's/^/-u /' | tr '\n' ' ')
S=lmux-e2e-acctfix
PORT=9343
ab() { agent-browser --session $S "$@"; }
js() { ab eval "$1"; }
# 명령을 부르고 "OK" 또는 "ERR <문구>"를 돌려준다.
inv() { js "window.__TAURI_INTERNALS__.invoke('$1', $2).then(() => 'OK', e => 'ERR ' + e)" | tr -d '"'; }
button() { ab find role button click --name "$1" --exact >/dev/null; }
shot() { ab screenshot "$(cygpath -w "$OUT/$1.png")" >/dev/null; }
check() { if eval "$2"; then echo "PASS $1"; else echo "FAIL $1"; FAILED=1; fi; }
until_ok() { local i; for i in $(seq 20); do eval "$1" && return 0; sleep 1; done; return 1; }
waitcheck() { if until_ok "$2"; then echo "PASS $1"; else echo "FAIL $1 ($3)"; FAILED=1; fi; }
saved() { node -pe "const s=require(process.argv[1]); $1" "$(cygpath -w "$OUT/data/state.json")"; }
EXE_WIN="$(cygpath -w "$EXE")"; export EXE_WIN
mypid() { powershell -NoProfile -Command '(Get-Process Lmux -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $env:EXE_WIN } | Select-Object -First 1).Id' | tr -d '\r'; }
[[ -z $(mypid) ]] || { echo "이미 실행 중인 같은 실행 파일이 있어요. 닫지 않고 중단해요" >&2; exit 2; }
close_app() {
  local pid; pid=$(mypid); [[ -n $pid ]] || return 0
  powershell -NoProfile -Command "\$p = Get-Process -Id $pid; [void]\$p.CloseMainWindow(); if (-not \$p.WaitForExit(15000)) { Stop-Process -Id $pid -Force }"
  sleep 2
}
# 화면에서 지금 계정 그대로 다시 연다(화면 터미널이 붙어야 입력이 가짜 claude에 닿는다).
reopen_ui() {
  button 'c1 계정 바꿔 다시 시작…'; sleep 1; button '다시 시작'; sleep 6
}
# Claude의 Stop 훅과 같은 주소로 대화 ID를 보낸다(창이 가려져 터미널이 그려지지 않아도 된다).
stop_hook() {
  local url; url=$(grep -o 'http://127.0.0.1:[0-9]*/event/[^"\\]*/Stop' "$OUT/data/hooks/$ID.json" | head -1)
  curl -s -m 3 -o /dev/null --data-binary "{\"session_id\":\"$1\"}" "$url"
}
banner() { js "[...document.querySelectorAll('$1')].map(e => e.innerText).join(' | ')" | tr -d '"'; }

H="$OUT/home"
mkdir -p "$OUT/bin" "$H/.claude" "$H/AppData/Local" "$H/AppData/Roaming"  # AppData가 없으면 WebView2가 안 뜬다
printf '#!/bin/sh\nexec node "%s" "$@"\n' "$(cygpath -m "$PWD/fake-claude.cjs")" > "$OUT/bin/claude"
printf 'export PATH="%s:$PATH"\n' "$(cygpath -u "$OUT/bin")" > "$H/.bash_profile"
export PATH="$OUT/bin:$PATH"
# 가짜 로그인(이메일·토큰). 토큰은 실제 값이 아니다.
login() {
  printf '{"oauthAccount":{"emailAddress":"%s"}}' "$1" > "$H/.claude.json"
  printf '{"claudeAiOauth":{"accessToken":"at-%s","refreshToken":"rt-%s"}}' "$2" "$2" > "$H/.claude/.credentials.json"
}
hex() { printf '%s' "$1" | od -An -tx1 | tr -d ' \n'; }
PROF_A="$OUT/data/claude-profiles/$(hex a@x.com)"
PROF_B="$OUT/data/claude-profiles/$(hex b@x.com)"

login a@x.com a1
env $CLEAN USERPROFILE="$(cygpath -w "$H")" HOME="$(cygpath -w "$H")" LMUX_DATA_DIR="$(cygpath -w "$OUT/data")" \
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=$PORT" "$EXE" >>"$OUT/app.log" 2>&1 &
sleep 6
ab --cdp $PORT snapshot -i >/dev/null
ab find role button click --name '취소' --exact >/dev/null 2>&1; sleep 1  # 첫 실행의 스킬 설치 안내(설치하지 않음)
js "window.__TAURI_INTERNALS__.invoke('get_settings').then(s=>window.__TAURI_INTERNALS__.invoke('save_settings',{settings:{...s,minimizeToTray:false,restoreSessions:false,autoSwitchClaude:false}}))" >/dev/null; sleep 1

echo '== 준비: 두 계정 등록(현재 b), 프로젝트와 Claude 세션'
check 'a 등록' '[[ $(inv claude_switch_register "{scope:\"default\"}") == OK ]]'
login b@x.com b1
check 'b 등록' '[[ $(inv claude_switch_register "{scope:\"default\"}") == OK ]]'
button '프로젝트 추가'; sleep 1
ab fill '#np-path' "$(cygpath -w "$OUT/pa")" >/dev/null; sleep 1
button '추가하고 세션 열기'; sleep 2  # 새 세션 창이 바로 열린다
ab fill '#ns-name' c1 >/dev/null
js "[...document.querySelectorAll('.segment')].find(l => l.textContent.trim().toLowerCase().startsWith('git')).querySelector('input').click()" >/dev/null
ab select '#ns-agent' claude >/dev/null
button '세션 열기'; sleep 6
ID=$(saved "s.sessions.find(x=>x.name==='c1').id")
check "세션 만들어짐($ID)" '[[ $ID == s* ]]'

echo '== 개별 계정 a로 다시 시작(사이드바)'
button 'c1 계정 바꿔 다시 시작…'; sleep 1
ab select '#ar-account' a@x.com >/dev/null
button '다시 시작'; sleep 6
check '세션 계정 a 저장' '[[ $(saved "s.sessions.find(x=>x.id===\"$ID\").account") == a@x.com ]]'
check '프로필에 a 로그인' 'grep -q at-a1 "$PROF_A/.credentials.json"'

echo '== A: 개별 세션이 쓰는 a로 기본 전환 → 거절 안내가 계정 창 안에 보임'
button '계정 사용량 패널 열기'; sleep 2
button 'a@x.com(으)로 전환'; sleep 1
button '전환 예약'; sleep 2
waitcheck '계정 창 안 안내' '[[ $(banner ".accounts-panel .banner") == *"개별 세션이 쓰고"* ]]' "$(banner '.accounts-panel .banner')"
shot 01-banner-in-modal
js "document.querySelector('.accounts-panel [aria-label=\"닫기\"], .accounts-panel .accounts-header button:last-child')?.click()" >/dev/null; sleep 1
js "document.querySelector('.accounts-overlay') && document.querySelector('.accounts-overlay').dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))" >/dev/null; sleep 1

echo '== C: 프로필에서 로그아웃 → 다시 열어도 낡은 보관 사본을 넣지 않고 /login 안내'
inv session_kill "{id:\"$ID\"}" >/dev/null; sleep 2
rm -f "$PROF_A/.credentials.json"
inv session_start "{id:\"$ID\",cols:80,rows:24}" > "$OUT/c.txt"; sleep 3
check 'C: 시작은 됨' '[[ $(cat "$OUT/c.txt") == OK ]]'
check 'C: 낡은 사본 안 넣음' '[[ ! -f $PROF_A/.credentials.json ]]'
waitcheck 'C: /login 안내' '[[ $(banner ".banner") == *"/login"* ]]' "$(banner '.banner')"
shot 02-stale

echo '== E: 프로필에 다른 계정(z) 로그인 → 지정 계정으로 열지 않음'
inv session_kill "{id:\"$ID\"}" >/dev/null; sleep 2
printf '{"claudeAiOauth":{"accessToken":"at-z","refreshToken":"rt-z"}}' > "$PROF_A/.credentials.json"
node -e 'const f=process.argv[1],j=JSON.parse(require("fs").readFileSync(f));j.oauthAccount={emailAddress:"zz@y.com"};require("fs").writeFileSync(f,JSON.stringify(j))' "$(cygpath -w "$PROF_A/.claude.json")"
R=$(inv session_start "{id:\"$ID\",cols:80,rows:24}")
check "E: 거절($R)" '[[ $R == ERR* && $R == *"zz***@y.com"* ]]'
rm -f "$PROF_A/.credentials.json"

echo '== D: 기본 로그인이 a가 된 뒤 "기본 계정"을 고르면 지정이 풀림'
login a@x.com a2
# 앱 밖에서 로그인을 바꿨으니 화면의 계정 목록을 새로 읽게 한다.
js "window.__TAURI_INTERNALS__.invoke('plugin:event|emit', {event: 'claude-switch-changed', payload: null}).then(() => 'OK', e => 'ERR ' + e)" > "$OUT/emit.txt"; sleep 2
button 'c1 계정 바꿔 다시 시작…'; sleep 1
ab select '#ar-account' '' >/dev/null
button '다시 시작'; sleep 6
check 'D: 지정 풀림' '[[ $(saved "s.sessions.find(x=>x.id===\"$ID\").account ?? \"none\"") == none ]]'

echo '== P: 지금 기본 로그인(a)을 골라도 고정이 남고, 변경 기록은 이메일을 가린다'
button 'c1 계정 바꿔 다시 시작…'; sleep 1
ab select '#ar-account' a@x.com >/dev/null
button '다시 시작'; sleep 6
check 'P: a로 고정' '[[ $(saved "s.sessions.find(x=>x.id===\"$ID\").account ?? \"none\"") == a@x.com ]]'
LOG="$OUT/data/diag/account-changes.log"
check 'P: 변경 기록' '[[ -f $LOG ]] && grep -qE "기본 -> 고정 #[0-9a-f]{8} via=restart" "$LOG" && ! grep -q "@" "$LOG"'
button 'c1 계정 바꿔 다시 시작…'; sleep 1
ab select '#ar-account' '' >/dev/null
button '다시 시작'; sleep 6
check 'P: 다시 기본으로' '[[ $(saved "s.sessions.find(x=>x.id===\"$ID\").account ?? \"none\"") == none ]]'

echo '== H: 대화 기록 없이 다른 계정(b)으로 → 새 대화 안내'
reopen_ui
check 'H: 기본 계정으로 다시 열림' '[[ $(saved "s.sessions.find(x=>x.id===\"$ID\").account ?? \"none\"") == none ]]'
stop_hook conv-h
waitcheck 'H: 대화 ID 저장' '[[ $(saved "s.sessions.find(x=>x.id===\"$ID\").agentSession ?? \"none\"") == conv-h ]]'
js "document.querySelectorAll('.banner button').forEach(b => b.click())" >/dev/null
button 'c1 계정 바꿔 다시 시작…'; sleep 1
ab select '#ar-account' b@x.com >/dev/null
button '다시 시작'; sleep 6
check 'H: b로 바뀜' '[[ $(saved "s.sessions.find(x=>x.id===\"$ID\").account") == b@x.com ]]'
waitcheck 'H: 새 대화 안내' '[[ $(banner ".banner") == *"새 대화로 시작"* ]]' "$(banner '.banner')"
check 'H: 대화 ID 지움' '[[ $(saved "s.sessions.find(x=>x.id===\"$ID\").agentSession ?? \"none\"") == none ]]'
shot 03-new-conversation

echo '== G: 기록 폴더를 읽지 못하면 계정은 그대로, 세션은 원래 계정으로 다시 열림'
reopen_ui
stop_hook conv-g
waitcheck 'G: 대화 ID 저장' '[[ $(saved "s.sessions.find(x=>x.id===\"$ID\").agentSession ?? \"none\"") == conv-g ]]'
rm -rf "$PROF_B/projects"; printf 'x' > "$PROF_B/projects"   # 폴더 자리에 파일: 읽기 오류
R=$(inv session_set_account "{id:\"$ID\",account:null}")
check "G: 실패와 다시 열림 안내($R)" '[[ $R == ERR*"원래 계정으로 다시 열었어요"* ]]'
check 'G: 계정 그대로 b' '[[ $(saved "s.sessions.find(x=>x.id===\"$ID\").account") == b@x.com ]]'
check 'G: 대화 ID 그대로' '[[ $(saved "s.sessions.find(x=>x.id===\"$ID\").agentSession") == conv-g ]]'
# 세션 행이 있고 점이 실행 계열(running·훅 상태)이어야 한다(행이 없거나 종료·실패·시작 전이면 실패).
gdot() { js "[...document.querySelectorAll('.sess-wrap')].find(r=>r.querySelector('.sess-name')?.textContent==='c1')?.querySelector('.dot')?.className ?? 'none'" | tr -d '"'; }
waitcheck 'G: 세션 실행 중' '[[ $(gdot) == "dot "* && ! $(gdot) =~ (exited|failed|idle|none) ]]' "$(gdot)"
shot 04-restored

check '화면 오류 없음' '[[ -z $(ab errors) ]]'
close_app
ab close >/dev/null
echo "screenshots: $OUT"
if [ -z "$FAILED" ]; then echo '=== 모두 통과'; else echo '=== 실패 있음'; exit 1; fi
