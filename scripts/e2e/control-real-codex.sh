#!/usr/bin/env bash
# 에이전트 제어(lmuxctl) 실제 Codex 확인: 상태 판별(idle·working·waiting)과 거절. 읽기 전용 샌드박스, 승인은 하지 않음. Codex 사용량을 쓴다. Git Bash에서 실행.
# 필요: agent-browser, node, 먼저 `npx tauri build --no-bundle`. 실행 중인 Lmux가 없어야 한다.
# 임시 데이터 폴더와 임시 프로젝트만 쓴다. 실행 중에는 앱 창을 건드리지 않는다.
cd "$(dirname "$0")"
ROOT="$(cd ../.. && pwd)"
export OUT="${OUT:-${TMPDIR:-/tmp}/lmux-e2e}/control-real"
rm -rf "$OUT"; mkdir -p "$OUT/data" "$OUT/work"
S=lmux-e2e-real
ab() { agent-browser --session $S "$@"; }
js() { ab eval "$1"; }
win() { powershell -NoProfile -ExecutionPolicy Bypass -File ./win.ps1 "$@"; }
button() { ab find role button click --name "$1" --exact >/dev/null; }
shot() { ab screenshot "$(cygpath -w "$OUT/$1.png")" >/dev/null; }
check() { if eval "$2"; then echo "PASS $1"; else echo "FAIL $1 [$(order)]"; FAILED=1; fi; }
# 패널 번호 순서의 세션 이름. 빈 패널은 "-".
order() { js "[...document.querySelectorAll('[data-pane]')].sort((a,b)=>a.dataset.pane-b.dataset.pane).map(p=>p.querySelector('.name')?.textContent??'-').join(',')" | tr -d '"'; }
focused() { js "document.querySelector('.pane.focused .name')?.textContent??'-'" | tr -d '"'; }
xterms() { js 'String(document.querySelectorAll(".xterm").length)' | tr -d '"'; }
saved() { node -pe "const s=require(process.argv[1]); $1" "$(cygpath -w "$OUT/data/state.json")"; }
key() { ab press "$1" >/dev/null; sleep 1; }
# 터미널에 친다. `keyboard type`은 터미널 밖에 초점이 있으면 초점을 터미널로 옮기므로 초점 확인에는 쓰지 않는다.
type_line() { ab keyboard type "$1" >/dev/null; ab press Enter >/dev/null; sleep 1; }
# 지금 초점이 있는 곳에 키를 하나씩 보낸다(초점을 옮기지 않는다).
press_line() { local i c; for ((i = 0; i < ${#1}; i++)); do c=${1:i:1}; [[ $c == ' ' ]] && c=Space; ab press "$c" >/dev/null; done; ab press Enter >/dev/null; sleep 1; }
# 키 입력이 초점 패널의 터미널로 가는 상태인지.
in_terminal() { js 'String(!!document.activeElement.closest(".pane.focused .xterm"))' | tr -d '"'; }
# JS 식이 가리키는 요소 안의 상대 위치를 화면 좌표로.
at() { js "(()=>{const r=($1).getBoundingClientRect(); return [Math.round(r.x+r.width*${2:-0.5}), Math.round(r.y+r.height*${3:-0.5})].join(' ')})()" | tr -d '"'; }
sess() { echo "[...document.querySelectorAll('.sess')].find(b=>b.querySelector('.sess-name').textContent==='$1')"; }
header() { echo "[...document.querySelectorAll('.pane .ph')].find(h=>h.querySelector('.name').textContent==='$1').querySelector('.dot')"; }
pane() { echo "document.querySelector('[data-pane=\"$1\"]')"; }
grab() { ab mouse move $1 >/dev/null; ab mouse down >/dev/null; }
move() { ab mouse move $(($1 + 12)) $2 >/dev/null; ab mouse move $1 $2 >/dev/null; sleep 1; }
release() { ab mouse up >/dev/null; sleep 1; }
# 초점이 있는 요소.
active() { js '(document.activeElement.getAttribute("aria-label")||document.activeElement.className)+"@"+(document.activeElement.closest("[data-pane]")?.dataset.pane??"-")' | tr -d '"'; }
click_at() { grab "$(at "$1")"; release; }
preview() { js 'document.querySelector(".drop-preview")?.textContent??""' | tr -d '"'; }

launch() {
  LMUX_DATA_DIR="$(cygpath -w "$OUT/data")" WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=9334' \
    "$ROOT/src-tauri/target/release/Lmux.exe" >"$OUT/app.log" 2>&1 &
  sleep 5
  ab --cdp 9334 snapshot -i >/dev/null
  win -Show 5 >/dev/null
  # 닫기 = 종료, 다시 열 때 자동 시작 없음. 트레이 숨김과 세션 복원(기본 켜짐)은 이 확인의 대상이 아니다.
  js "window.__TAURI_INTERNALS__.invoke('get_settings').then(s=>window.__TAURI_INTERNALS__.invoke('save_settings',{settings:{...s,minimizeToTray:false,restoreSessions:false}}))" >/dev/null; sleep 1
}
sidebar_new() { js "document.querySelector('.btn.wide').click()" >/dev/null; sleep 1; }
new_session() { # 이름
  sidebar_new
  ab fill '#ns-name' "$1" >/dev/null
  js "[...document.querySelectorAll('.segment')].find(l => l.textContent.trim().startsWith('cmd')).querySelector('input').click()" >/dev/null
  ab select '#ns-agent' none >/dev/null
  button '세션 열기'; sleep 4
}
# 지금 초점 셸이 어느 세션인지 파일에 남긴다.
who() { rm -f "$OUT/work/$1"; [[ $(in_terminal) == true ]] || { echo NOFOCUS; return; }; type_line "echo %ME%> $1"; for _ in $(seq 8); do [[ -s "$OUT/work/$1" ]] && break; sleep 1; done; tr -d ' \r\n' < "$OUT/work/$1" 2>/dev/null; }


echo '== 실제 Codex로 상태 판별 확인 (읽기 전용 샌드박스, 임시 폴더, 승인은 하지 않음)'
export LMUX_DATA_DIR="$(cygpath -w "$OUT/data")"
mkdir -p "$OUT/bin"
REAL="$(command -v codex.cmd || echo "$APPDATA/npm/codex.cmd")"
printf '@echo off\r\n"%s" -s read-only -a on-request %%*\r\n' "$(cygpath -w "$REAL")" > "$OUT/bin/codex.cmd"
export PATH="$OUT/bin:$PATH"
CTL="$(cygpath -w "$ROOT/src-tauri/target/release/lmuxctl.exe")"
launch
button '프로젝트 추가'; sleep 1
ab fill '#np-path' "$(cygpath -w "$OUT/work")" >/dev/null; sleep 1
button '추가하고 세션 열기'; sleep 1; button '닫기'; sleep 1
new_session '호출자'
CALLER=$(node -pe "require(process.argv[1]).sessions[0].id" "$(cygpath -w "$OUT/data/state.json")")
ctl() { LMUX_SESSION_ID="$CALLER" "$CTL" "$@"; }
state() { ctl sessions | grep " codex " | awk '{print $3}'; }
until_state() { local want="$1" max="$2" i; for ((i = 0; i < max; i++)); do [[ $(state) == "$want" ]] && return 0; sleep 1; done; return 1; }

ctl spawn codex > "$OUT/sp.txt" 2>&1
check '실제 Codex를 숨김 세션으로 띄움' '[[ $(cat "$OUT/sp.txt") == *codex*숨김* ]]'
until_state idle 60; RC=$?
check '실제 Codex 시작 후 idle로 판별됨' '[[ $RC == 0 ]]'
ctl screen codex > "$OUT/real-idle.txt"; echo "--- 실제 Codex idle 화면(앞 12줄)"; head -12 "$OUT/real-idle.txt"

ctl send codex "Reply with just the word pong. Do not use any tools." > "$OUT/r1.txt" 2>&1; RC=$?
check '실제 Codex에 지시 전송' '[[ $RC == 0 ]]'
SEEN=""; for i in $(seq 40); do s=$(state); [[ "$SEEN" != *"$s"* ]] && SEEN="$SEEN $s"; [[ $s == idle && $i -gt 3 ]] && break; sleep 1; done
echo "관찰한 상태 순서:$SEEN"
check '작업 중(working)을 거쳐 idle로 돌아옴' '[[ "$SEEN" == *working* && $(state) == idle ]]'
ctl screen codex --lines 60 > "$OUT/r1-screen.txt"
check '실제 화면에 응답 pong이 보임' 'grep -qi "pong" "$OUT/r1-screen.txt"'

ctl send codex "Create a file named probe.txt in the current directory containing the word hi. Do it right now without asking me questions." > "$OUT/r2.txt" 2>&1
until_state waiting 90; RC=$?
check '파일 쓰기 요청이 승인 대기(waiting)로 판별됨' '[[ $RC == 0 ]]'
ctl screen codex --lines 60 > "$OUT/r2-screen.txt"; echo "--- 승인 대기 화면(뒤 14줄)"; tail -14 "$OUT/r2-screen.txt"
ctl send codex "끼어들기" > "$OUT/r3.txt" 2>&1; RC=$?
check '승인 대기 중에는 거절(1)' '[[ $RC == 1 && $(cat "$OUT/r3.txt") == *승인* ]]'
check '승인하지 않았으므로 probe.txt는 만들어지지 않음' '[[ ! -e "$OUT/work/probe.txt" ]]'
check '기록에 Codex 버전이 남음' 'grep -q "codex 0\." "$OUT/data/control.log"'
head -3 "$OUT/data/control.log"

win -Close | tee "$OUT/close.txt"
check '종료와 자식 정리' 'grep -q "survivors: 0" "$OUT/close.txt"'
echo "screenshots: $OUT"
if [ -z "$FAILED" ]; then echo '=== 모두 통과'; else echo '=== 실패 있음'; exit 1; fi
