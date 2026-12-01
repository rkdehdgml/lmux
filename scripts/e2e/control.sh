#!/usr/bin/env bash
# 에이전트 제어(lmuxctl) 실행 확인: 가짜 Codex로 sessions·spawn·wait·send·screen과 거절 규칙. Git Bash에서 실행.
# 필요: agent-browser, node, 먼저 `npx tauri build --no-bundle`. 실행 중인 Lmux가 없어야 한다.
# 임시 데이터 폴더와 임시 프로젝트만 쓴다. 실행 중에는 앱 창을 건드리지 않는다.
cd "$(dirname "$0")"
ROOT="$(cd ../.. && pwd)"
export OUT="${OUT:-${TMPDIR:-/tmp}/lmux-e2e}/control"
rm -rf "$OUT"; mkdir -p "$OUT/data" "$OUT/work"
S=lmux-e2e-control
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


echo '== 에이전트 제어(lmuxctl): 가짜 Codex로 전체 흐름'
export LMUX_DATA_DIR="$(cygpath -w "$OUT/data")"
mkdir -p "$OUT/bin"
FAKE="$(cygpath -w "$PWD/fake-codex.cjs")"
printf '@echo off\r\nnode "%s" %%*\r\n' "$FAKE" > "$OUT/bin/codex.cmd"
export PATH="$OUT/bin:$PATH"   # 세션이 이 codex를 먼저 찾게 한다
CTL="$(cygpath -w "$ROOT/src-tauri/target/release/lmuxctl.exe")"
launch
button '프로젝트 추가'; sleep 1
ab fill '#np-path' "$(cygpath -w "$OUT/work")" >/dev/null; sleep 1
button '추가하고 세션 열기'; sleep 1; button '닫기'; sleep 1
new_session '호출자'
CALLER=$(node -pe "require(process.argv[1]).sessions[0].id" "$(cygpath -w "$OUT/data/state.json")")
# 세션 안에서: 환경 변수와 PATH가 들어 있는가
type_line 'echo %LMUX_SESSION_ID%> id.txt & where lmuxctl > where.txt & lmuxctl sessions > list.txt'
for _ in $(seq 10); do [[ -s "$OUT/work/list.txt" ]] && break; sleep 1; done
check '세션 안에 LMUX_SESSION_ID가 들어 있음' '[[ $(tr -d " \r\n" < "$OUT/work/id.txt") == "$CALLER" ]]'
check '세션 PATH에서 lmuxctl을 찾음' 'grep -qi "lmuxctl.exe" "$OUT/work/where.txt"'
check '세션 안에서 lmuxctl sessions가 동작하고 자신을 (나)로 표시' 'grep -q "(나)" "$OUT/work/list.txt"'

ctl() { LMUX_SESSION_ID="$CALLER" "$CTL" "$@"; }
PORT=$(node -pe "require(process.argv[1]).port" "$(cygpath -w "$OUT/data/control.json")")
check 'control.json이 있고 토큰은 64자 hex' '[[ $(node -pe "const j=require(process.argv[1]);String(/^[0-9a-f]{64}$/.test(j.token)&&j.port>0)" "$(cygpath -w "$OUT/data/control.json")") == true ]]'
check '토큰 없이 접속하면 404' '[[ $(curl.exe -s -o NUL -w "%{http_code}" "http://127.0.0.1:$PORT/v1/sessions") == 404 ]]'
check '틀린 토큰은 404' '[[ $(curl.exe -s -o NUL -w "%{http_code}" -H "Authorization: Bearer wrong" "http://127.0.0.1:$PORT/v1/sessions") == 404 ]]'

ctl sessions > "$OUT/s0.txt"
check 'sessions: 처음에는 에이전트 세션이 없음' '[[ $(grep -c "claude\|codex" "$OUT/s0.txt") == 0 ]]'
ctl send codex hi > "$OUT/e1.txt" 2>&1; RC=$?
check 'Codex가 없을 때 send는 거절(1)되고 spawn을 안내' '[[ $RC == 1 && $(cat "$OUT/e1.txt") == *spawn* ]]'

XT0=$(js 'String(document.querySelectorAll(".xterm").length)' | tr -d '"')
ctl spawn codex > "$OUT/sp.txt" 2>&1; RC=$?
check 'spawn codex 성공' '[[ $RC == 0 && $(cat "$OUT/sp.txt") == *숨김* ]]'
sleep 2
check '사이드바에 "Codex (자동)"가 나타남' '[[ $(js "document.querySelector(\".sidebar\").innerText" | tr -d \") == *"Codex (자동)"* ]]'
check '사이드바에 실행 중·숨김으로 표시(시작 전이 아님)' '[[ $(js "document.querySelector(\".sidebar\").innerText.replace(/\n+/g,\" | \")" | tr -d \") == *"Codex (자동) | 실행 중 · 숨김"* ]]'
check '숨김 세션이라 터미널 화면 수는 그대로' '[[ $(js "String(document.querySelectorAll(\".xterm\").length)" | tr -d \") == "$XT0" ]]'
ctl spawn codex > "$OUT/sp2.txt" 2>&1
check '같은 종류는 다시 만들지 않고 재사용' '[[ $(cut -c1-6 "$OUT/sp.txt" | tr -d " ") == $(cut -c1-6 "$OUT/sp2.txt" | tr -d " ") ]]'
shot 01-spawned

ctl wait codex --idle 2 --timeout 40; RC=$?
check 'wait: 출력이 멈추면 반환' '[[ $RC == 0 ]]'
ctl sessions > "$OUT/s1.txt"
check 'sessions: Codex가 idle·숨김' 'grep -q "codex.*idle.*숨김" "$OUT/s1.txt"'
ctl screen codex > "$OUT/sc.txt"
check 'screen: 입력줄이 보임' 'grep -q "Ask Codex to do anything" "$OUT/sc.txt"'

printf '첫 지시\n두 번째 줄\n' | ctl send codex - > "$OUT/sd1.txt" 2>&1; RC=$?
check 'send: idle일 때 보내짐' '[[ $RC == 0 ]]'
sleep 1
check '가짜 Codex가 괄호 표식 없이 여러 줄 지시를 그대로 받음' '[[ $(head -c 400 "$OUT/work/received.txt") == *"첫 지시"*"두 번째 줄"* ]]'
ctl send codex "바로 또 보냄" > "$OUT/sd2.txt" 2>&1; RC=$?
check 'send: 작업 중이면 거절(1)' '[[ $RC == 1 && $(cat "$OUT/sd2.txt") == *"작업 중"* ]]'
ctl send codex "기다렸다 보냄" --wait 30 > "$OUT/sd3.txt" 2>&1; RC=$?
check 'send --wait: 쉴 때까지 기다렸다가 보냄' '[[ $RC == 0 ]]'
sleep 1
check '두 지시가 모두 도착(거절된 지시는 없음)' 'grep -q "기다렸다 보냄" "$OUT/work/received.txt" && ! grep -q "바로 또 보냄" "$OUT/work/received.txt"'

ctl wait codex --idle 2 --timeout 40 >/dev/null
ctl send codex "NEEDAPPROVAL 요청" --wait 10 >/dev/null 2>&1
sleep 2
ctl sessions > "$OUT/s2.txt"
check '승인 질문이 뜨면 상태가 waiting' 'grep -q "codex.*waiting" "$OUT/s2.txt"'
ctl send codex "끼어들기" > "$OUT/sd4.txt" 2>&1; RC=$?
check '승인 대기 중에는 거절(1)하고 사용자가 답해야 한다고 안내' '[[ $RC == 1 && $(cat "$OUT/sd4.txt") == *승인* ]]'
check '승인 대기 중 거절된 지시는 전달되지 않음' '! grep -q "끼어들기" "$OUT/work/received.txt"'
shot 02-waiting

CODEX=$(ctl spawn codex | cut -c1-6 | tr -d ' ')
LMUX_SESSION_ID="$CODEX" "$CTL" send "$CODEX" "자기에게" > "$OUT/self.txt" 2>&1; RC=$?
check '자기 자신에게는 거절(1)' '[[ $RC == 1 && $(cat "$OUT/self.txt") == *"자기 자신"* ]]'
LMUX_SESSION_ID="$CODEX" "$CTL" send "$CALLER" "셸에게" > "$OUT/shell.txt" 2>&1; RC=$?   # 호출자가 달라야 "자기 자신" 검사에 먼저 걸리지 않는다
check '에이전트가 아닌 셸 세션은 거절(1)' '[[ $RC == 1 && $(cat "$OUT/shell.txt") == *"에이전트"* ]]'
ctl send codex $'a\x1b[31mb' > "$OUT/esc.txt" 2>&1; RC=$?
check '제어 문자가 든 지시는 거절(1)' '[[ $RC == 1 ]]'

# 에이전트가 끝나 셸만 남은 세션에 보낸 지시가 셸 명령으로 실행되면 안 된다(교차검증에서 나온 가장 위험한 경우).
ctl wait codex --idle 2 --timeout 40 >/dev/null
ctl send codex "EXITNOW" --wait 30 >/dev/null 2>&1
sleep 5
ctl sessions > "$OUT/s3.txt"
check 'Codex가 끝나 셸만 남으면 상태가 알 수 없음(idle이 아님)' 'grep -q "codex.*unknown\|codex.*중지" "$OUT/s3.txt" && ! grep -q "codex.*idle" "$OUT/s3.txt"'
ctl send codex "echo PWNED> pwned.txt" > "$OUT/after-exit.txt" 2>&1; RC=$?
sleep 2
check '남은 셸에는 지시를 보내지 않고 거절(1)' '[[ $RC == 1 ]]'
check '남은 셸에서 지시가 명령으로 실행되지 않음' '[[ ! -e "$OUT/work/pwned.txt" ]]'
shot 03-after-exit

check '기록 파일에 보낸 지시와 Codex 버전이 남음' 'grep -q "첫 지시" "$OUT/data/control.log" && grep -q "codex 0.172.0" "$OUT/data/control.log"'
check '기록에 거절된 지시는 없음' '! grep -q "끼어들기" "$OUT/data/control.log"'
check '화면 오류 없음' '[[ -z $(ab errors) ]]'

win -Close | tee "$OUT/close.txt"
check '종료와 자식 정리' 'grep -q "survivors: 0" "$OUT/close.txt"'
check '종료하면 control.json이 지워짐' '[[ ! -e "$OUT/data/control.json" ]]'
ctl sessions > "$OUT/off.txt" 2>&1; RC=$?
check '앱이 꺼진 뒤 lmuxctl은 종료 코드 2' '[[ $RC == 2 && $(cat "$OUT/off.txt") == *"실행 중이 아니에요"* ]]'
echo "screenshots: $OUT"
if [ -z "$FAILED" ]; then echo '=== 모두 통과'; else echo '=== 실패 있음'; exit 1; fi
