#!/usr/bin/env bash
# 3단계 실행 확인: 화면 분할(단추·단축키·끌어다 놓기·경계선·저장·재시작). Git Bash에서 실행.
# 필요: agent-browser, node, 먼저 `npx tauri build --no-bundle`. 실행 중인 Lmux가 없어야 한다.
# 임시 데이터 폴더와 임시 프로젝트만 쓰고 에이전트는 띄우지 않는다. 실행 중에는 앱 창을 건드리지 않는다.
cd "$(dirname "$0")"
ROOT="$(cd ../.. && pwd)"
export OUT="${OUT:-${TMPDIR:-/tmp}/lmux-e2e}/rename"
rm -rf "$OUT"; mkdir -p "$OUT/data" "$OUT/work"
S=lmux-e2e-rename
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


echo '== 프로젝트·세션 이름 바꾸기'
launch
button '프로젝트 추가'; sleep 1
ab fill '#np-path' "$(cygpath -w "$OUT/work")" >/dev/null; sleep 1
button '추가하고 세션 열기'; sleep 1; button '닫기'; sleep 1
new_session '옛세션'
sidebar_text() { js 'document.querySelector(".sidebar").innerText.replace(/\n+/g," | ")'; }
state_name() { node -pe "const s=require(process.argv[1]); $1" "$(cygpath -w "$OUT/data/state.json")"; }
check '처음 이름' '[[ $(sidebar_text) == *"work"* && $(sidebar_text) == *"옛세션"* ]]'

button 'work 이름 바꾸기'; sleep 1
check '프로젝트 입력칸이 열리고 이름이 채워짐' '[[ $(js "document.activeElement.getAttribute(\"aria-label\")+\"=\"+document.activeElement.value" | tr -d \") == "work 이름=work" ]]'
shot 01-editing-project
ab keyboard type '새 프로젝트' >/dev/null; ab press Enter >/dev/null; sleep 1
check '프로젝트 이름이 화면에 반영' '[[ $(sidebar_text) == *"새 프로젝트"* && $(sidebar_text) != *"work"* ]]'
check '프로젝트 이름이 저장 파일에 반영' '[[ $(state_name "s.projects[0].name") == "새 프로젝트" ]]'

button '옛세션 이름 바꾸기'; sleep 1
ab keyboard type '검증 세션' >/dev/null; ab press Enter >/dev/null; sleep 1
check '세션 이름이 화면에 반영' '[[ $(sidebar_text) == *"검증 세션"* && $(sidebar_text) != *"옛세션"* ]]'
check '세션 이름이 저장 파일에 반영' '[[ $(state_name "s.sessions[0].name") == "검증 세션" ]]'
check '터미널은 그대로(다시 만들지 않음)' '[[ $(js "String(document.querySelectorAll(\".xterm\").length)" | tr -d \") == 1 ]]'
shot 02-renamed

button '새 프로젝트 이름 바꾸기'; sleep 1
ab keyboard type '취소할 이름' >/dev/null; ab press Escape >/dev/null; sleep 1
check 'Esc로 취소하면 그대로' '[[ $(sidebar_text) == *"새 프로젝트"* && $(sidebar_text) != *"취소할 이름"* ]]'

js "window.__TAURI_INTERNALS__.invoke('session_rename',{id:'s1',name:'   '}).then(()=>'ok',e=>String(e))" > "$OUT/empty.txt"
check '백엔드도 빈 이름을 거절' 'grep -q "1~60자" "$OUT/empty.txt"'
check '화면 오류 없음' '[[ -z $(ab errors) ]]'
win -Close | tee "$OUT/close.txt"
check '종료와 자식 정리' 'grep -q "survivors: 0" "$OUT/close.txt"'
echo "screenshots: $OUT"
if [ -z "$FAILED" ]; then echo '=== 모두 통과'; else echo '=== 실패 있음'; exit 1; fi
