#!/usr/bin/env bash
# 세션 묶음 실행 확인: 끌어서 묶기·거부·순서 바꾸기·묶음에서 빼기·Esc 취소·클릭 영역·삭제·재시작 유지. Git Bash에서 실행.
# 필요: agent-browser, node, 테스트 전용 앱 ID 빌드(E2E_TARGET, resume.sh 머리말 참고).
# 임시 데이터 폴더·임시 프로젝트·별도 디버그 포트(9337)만 쓴다. 사용자의 Lmux는 건드리지 않는다(창은 이 스크립트가 띄운 PID로만 닫는다).
cd "$(dirname "$0")"
ROOT="$(cd ../.. && pwd)"
export OUT="${OUT:-${TMPDIR:-/tmp}/lmux-e2e}/groups"
rm -rf "$OUT"; mkdir -p "$OUT/data" "$OUT/pa" "$OUT/pb"
[[ -n $E2E_TARGET ]] || { echo "E2E_TARGET이 필요해요(테스트 전용 앱 ID 빌드 폴더)" >&2; exit 2; }
EXE="$E2E_TARGET/release/Lmux.exe"
[[ -f $EXE ]] || { echo "실행 파일이 없어요: $EXE" >&2; exit 2; }
[[ $(cygpath -w "$EXE") == *"\AppData\Local\Lmux\\"* ]] && { echo "설치된 Lmux는 쓰지 않아요" >&2; exit 2; }
CLEAN=$(env | grep -oE '^(CLAUDE[A-Z_]*|AI_AGENT|CODEX_COMPANION[A-Z_]*|LMUX_SESSION_ID|LMUX_CLI)' | sed 's/^/-u /' | tr '
' ' ')
S=lmux-e2e-groups
PORT=9337
ab() { agent-browser --session $S "$@"; }
js() { ab eval "$1"; }
button() { ab find role button click --name "$1" --exact >/dev/null; }
shot() { ab screenshot "$(cygpath -w "$OUT/$1.png")" >/dev/null; }
check() { if eval "$2"; then echo "PASS $1"; else echo "FAIL $1"; FAILED=1; fi; }
saved() { node -pe "const s=require(process.argv[1]); $1" "$(cygpath -w "$OUT/data/state.json")"; }
EXE_WIN="$(cygpath -w "$EXE")"; export EXE_WIN
mypid() { powershell -NoProfile -Command '(Get-Process Lmux -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $env:EXE_WIN } | Select-Object -First 1).Id' | tr -d '\r'; }
[[ -z $(mypid) ]] || { echo "이미 실행 중인 같은 실행 파일이 있어요. 닫지 않고 중단해요" >&2; exit 2; }
close_app() {
  local pid; pid=$(mypid); [[ -n $pid ]] || return 0
  powershell -NoProfile -Command "\$p = Get-Process -Id $pid; [void]\$p.CloseMainWindow(); if (-not \$p.WaitForExit(15000)) { Stop-Process -Id $pid -Force }"
  sleep 2
}
launch() {
  env $CLEAN LMUX_DATA_DIR="$(cygpath -w "$OUT/data")" \
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=$PORT" "$EXE" >>"$OUT/app.log" 2>&1 &
  sleep 6
  ab --cdp $PORT snapshot -i >/dev/null
  js "window.__TAURI_INTERNALS__.invoke('get_settings').then(s=>window.__TAURI_INTERNALS__.invoke('save_settings',{settings:{...s,minimizeToTray:false,restoreSessions:false}}))" >/dev/null; sleep 1
}
# 묶음을 "세션1+세션2|세션3+세션4" 꼴로(저장 파일 기준).
gnames() { saved "(()=>{const n=Object.fromEntries(s.sessions.map(x=>[x.id,x.name]));return (s.groups||[]).map(g=>g.members.map(i=>n[i]).join('+')).join('|')})()"; }
# 패널 번호 순서의 세션 이름.
order() { js "[...document.querySelectorAll('[data-pane]')].sort((a,b)=>a.dataset.pane-b.dataset.pane).map(p=>p.querySelector('.name')?.textContent??'-').join(',')" | tr -d '"'; }
at() { js "(()=>{const r=($1).getBoundingClientRect(); return [Math.round(r.x+r.width*${2:-0.5}), Math.round(r.y+r.height*${3:-0.5})].join(' ')})()" | tr -d '"'; }
row() { echo "[...document.querySelectorAll('.sess-wrap')].find(r=>r.querySelector('.sess-name')?.textContent==='$1')"; }
ghead() { echo "document.querySelector('.sess-group-head')"; }
proj() { echo "[...document.querySelectorAll('.project')].find(p=>p.querySelector('.project-name')?.textContent==='$1').querySelector('.project-head')"; }
note() { js "document.querySelector('.drop-note')?.textContent??''" | tr -d '"'; }
mark() { js "document.querySelector('.sidebar .drop-merge,.sidebar .drop-join,.sidebar .drop-before,.sidebar .drop-after,.sidebar .drop-bad,.sidebar .project-head.drop-free')?.className??''" | tr -d '"'; }
banner() { js "document.querySelector('.banner')?.innerText??''" | tr -d '"'; }
dismiss() { js "document.querySelector('.banner button')?.click()" >/dev/null; }
sessions_in_state() { saved "s.sessions.map(x=>x.name).join(',')"; }
# 세션 `$1`을 `$2`(JS 식) 안의 (fx,fy) 위치로 끌어 놓는다. 놓기 직전의 안내 문구·표시를 MID_NOTE·MID_MARK에 남긴다.
# 환경변수 NO_RELEASE=1이면 놓지 않고 멈춘다(Esc 시험용).
dragdrop() {
  # 사이드바가 스크롤되는 길이면 끌 줄이 보이게 먼저 가운데로 옮긴다(대상은 가까이 있는 경우만 시험한다).
  js "($(row "$1")).scrollIntoView({block:'nearest'})" >/dev/null; sleep 0.3
  local from to; from=$(at "$(row "$1")" 0.5 0.5); to=$(at "$2" "${3:-0.5}" "${4:-0.5}")
  ab mouse move $from >/dev/null; ab mouse down >/dev/null
  ab mouse move $(( ${from% *} + 14 )) $(( ${from#* } + 4 )) >/dev/null
  ab mouse move $to >/dev/null; sleep 1
  MID_NOTE=$(note); MID_MARK=$(mark)
  MID_GHOST=$(js "document.querySelector('.drag-ghost')?.textContent??''" | tr -d '"')
  [[ -n $NO_RELEASE ]] && return 0
  ab mouse up >/dev/null; sleep 2
}
# 사이드바 줄의 상태 점 클래스(running·idle 등). 묶음 멤버 줄도 찾는다.
dot() { js "[...document.querySelectorAll('[data-member],[data-sess]')].find(r=>r.querySelector('.sess-name')?.textContent==='$1')?.querySelector('.dot')?.className??'none'" | tr -d '"'; }
new_session() { # 프로젝트 이름, 세션 이름, 셸 이름 앞부분(기본 cmd), 에이전트 없이
  # 머리줄의 작업 단추는 마우스를 올려야 나타난다(사이드바 개선 D124). 사용자처럼 먼저 올린다.
  ab mouse move $(at "$(proj "$1")" 0.3 0.5) >/dev/null; sleep 0.4
  button "$1 새 세션"; sleep 1
  ab fill '#ns-name' "$2" >/dev/null
  js "[...document.querySelectorAll('.segment')].find(l => l.textContent.trim().toLowerCase().startsWith('${3:-cmd}')).querySelector('input').click()" >/dev/null
  ab select '#ns-agent' none >/dev/null
  button '세션 열기'; sleep 3
}

echo '== 시작: 프로젝트 둘, 세션 여섯'
launch
button '프로젝트 추가'; sleep 1
ab fill '#np-path' "$(cygpath -w "$OUT/pa")" >/dev/null; sleep 1
button '추가하고 세션 열기'; sleep 1; button '닫기'; sleep 1
button '프로젝트 추가'; sleep 1
ab fill '#np-path' "$(cygpath -w "$OUT/pb")" >/dev/null; sleep 1
button '추가하고 세션 열기'; sleep 1; button '닫기'; sleep 1
for n in 세션1 세션2 세션3 세션4 세션5; do new_session pa $n; done
new_session pb B세션
check '세션 여섯 개가 만들어짐' '[[ $(sessions_in_state) == "세션1,세션2,세션3,세션4,세션5,B세션" ]]'
check '묶음이 없는 처음 상태' '[[ -z $(gnames) ]]'
check '화면 오류 없음(시작)' '[[ -z $(ab errors) ]]'
shot 01-start

echo '== 묶기'
dragdrop 세션2 "$(row 세션1)" 0.5 0.5
check '끄는 중 "새 묶음" 안내와 파란 표시' '[[ $MID_NOTE == *"새 묶음"* && $MID_MARK == *drop-merge* ]]'
check '끄는 중 커서를 따라다니는 이름표에 세션 이름' '[[ $MID_GHOST == "세션2" ]]'
check '놓은 뒤에는 이름표가 사라짐' '[[ -z $(js "document.querySelector(\".drag-ghost\")?.textContent??\"\"" | tr -d \") ]]'
check '세션 이름 밑에 종류(셸 · cmd)가 작게 보임' '[[ $(js "document.querySelector(\".sess-kind\")?.textContent??\"\"" | tr -d \") == *cmd* ]]'
check '세션2를 세션1 위에 놓으면 묶음 [세션1, 세션2]' '[[ $(gnames) == "세션1+세션2" ]]'
check '사이드바에 묶음 카드 하나' '[[ $(js "String(document.querySelectorAll(\".sess-group\").length)" | tr -d \") == 1 ]]'
check '묶음을 만들면 2분할로 열림(순서대로)' '[[ $(order) == "세션1,세션2" ]]'
shot 02-group2
dragdrop 세션3 "$(ghead)" 0.5 0.5
check '묶음 카드에 놓으면 끝에 붙음' '[[ $(gnames) == "세션1+세션2+세션3" ]]'
check '3분할(순서 유지)' '[[ $(order) == "세션1,세션2,세션3" ]]'
dragdrop 세션4 "$(ghead)" 0.5 0.5
check '4개까지 묶임' '[[ $(gnames) == "세션1+세션2+세션3+세션4" ]]'
check '4분할' '[[ $(order) == "세션1,세션2,세션3,세션4" ]]'
shot 03-group4

echo '== 거부: 5번째, 다른 프로젝트'
dragdrop 세션5 "$(ghead)" 0.5 0.5
check '끄는 중 빨간 표시와 거부 문구' '[[ $MID_MARK == *drop-bad* && $MID_NOTE == *"최대 4개까지"* ]]'
check '5번째는 묶이지 않고 알림이 뜸' '[[ $(gnames) == "세션1+세션2+세션3+세션4" && $(banner) == *"최대 4개까지 세션을 묶을 수 있고 4개까지 분할이 가능합니다."* ]]'
dismiss
dragdrop B세션 "$(row 세션1)" 0.5 0.5
check '끄는 중 다른 프로젝트 거부 표시' '[[ $MID_MARK == *drop-bad* && $MID_NOTE == *"다른 프로젝트"* ]]'
check '다른 프로젝트 세션은 묶이지 않음' '[[ $(gnames) == "세션1+세션2+세션3+세션4" && $(banner) == *"다른 프로젝트의 세션과는 묶을 수 없어요"* ]]'
dismiss

echo '== 묶음 안 순서 바꾸기(분할 화면 순서에 반영)'
dragdrop 세션3 "$(row 세션1)" 0.5 0.15
check '멤버 위쪽 가장자리에 놓으면 그 앞으로 (파란 줄)' '[[ $MID_MARK == *drop-before* ]]'
check '묶음 안 순서가 바뀜' '[[ $(gnames) == "세션3+세션1+세션2+세션4" ]]'
check '분할 화면 순서도 바뀜' '[[ $(order) == "세션3,세션1,세션2,세션4" ]]'
dragdrop 세션3 "$(row 세션4)" 0.5 0.85
check '멤버 아래쪽 가장자리에 놓으면 그 뒤로 (파란 줄)' '[[ $MID_MARK == *drop-after* ]]'
check '맨 뒤로 옮겨짐' '[[ $(gnames) == "세션1+세션2+세션4+세션3" && $(order) == "세션1,세션2,세션4,세션3" ]]'
shot 04-reordered

echo '== 묶음에서 빼기(프로젝트 이름 위)'
dragdrop 세션4 "$(proj pa)" 0.3 0.5
check '끄는 중 "묶음에서 빼기" 안내' '[[ $MID_NOTE == *"묶음에서 빼기"* ]]'
check '세션4가 빠져나옴' '[[ $(gnames) == "세션1+세션2+세션3" ]]'
check '펼쳐 둔 4분할이 3분할로 줄어듦' '[[ $(order) == "세션1,세션2,세션3" ]]'
check '빠진 세션은 단독 줄로 보임' '[[ $(js "String(!!document.querySelector(\"[data-sess]\") && [...document.querySelectorAll(\"[data-sess] .sess-name\")].some(n=>n.textContent===\"세션4\"))" | tr -d \") == true ]]'
# 사이드바 빈 곳: 마지막 프로젝트 아래 20px(옛 .side-note는 필터가 비었을 때만 나타나 더는 쓸 수 없다).
dragdrop 세션3 "({getBoundingClientRect:()=>{const r=[...document.querySelectorAll('.project')].pop().getBoundingClientRect();return {x:r.x,y:r.bottom+20,width:r.width,height:0}}})" 0.5 0
check '끄는 중 사이드바 빈 곳에서도 "묶음에서 빼기" 안내' '[[ $MID_NOTE == *"묶음에서 빼기"* ]]'
check '사이드바 빈 곳에 놓아도 세션3이 빠져나옴' '[[ $(gnames) == "세션1+세션2" ]]'
check '3분할이 2분할로 줄어듦' '[[ $(order) == "세션1,세션2" ]]'
dragdrop 세션2 "$(proj pa)" 0.3 0.5
check '1개만 남으면 묶음이 해제됨' '[[ -z $(gnames) && $(js "String(document.querySelectorAll(\".sess-group\").length)" | tr -d \") == 0 ]]'
check '묶음이 풀리면 남은 세션 하나만 단일 화면' '[[ $(order) == "세션1" ]]'
shot 05-dissolved

echo '== 클릭 영역: 줄의 네 모서리 근처 어디에 놓아도 같은 줄로 인식'
for pos in "0.08 0.5" "0.92 0.5" "0.5 0.35" "0.5 0.65"; do
  set -- $pos
  NO_RELEASE=1 dragdrop 세션2 "$(row 세션1)" $1 $2 # 사이드바가 스크롤되므로 서로 가까운 줄로 시험한다
  check "줄 안쪽($pos)에서 새 묶음 표시" '[[ $MID_NOTE == *"새 묶음"* && $MID_MARK == *drop-merge* ]]'
  ab press Escape >/dev/null; ab mouse up >/dev/null; sleep 1
done
check '위 시험들로 아무것도 묶이지 않음' '[[ -z $(gnames) ]]'

echo '== Esc 취소와 커서'
NO_RELEASE=1 dragdrop 세션2 "$(row 세션1)" 0.5 0.5
check '끄는 중 body에 dragging 표시' '[[ $(js "String(document.body.classList.contains(\"dragging\"))" | tr -d \") == true ]]'
check '끄는 중에도 커서가 기본 화살표(손바닥 아님)' '[[ $(js "getComputedStyle(document.querySelector(\".sess\")).cursor" | tr -d \") == default ]]'
ab press Escape >/dev/null; sleep 1
ab mouse up >/dev/null; sleep 1
check 'Esc로 취소하면 묶이지 않음' '[[ -z $(gnames) ]]'
check '취소 뒤 dragging 표시가 사라짐' '[[ $(js "String(document.body.classList.contains(\"dragging\"))" | tr -d \") == false ]]'
check '평소에도 줄 커서는 손가락이 아님' '[[ $(js "getComputedStyle(document.querySelector(\".sess\")).cursor" | tr -d \") == default ]]'

echo '== 클릭: 묶음은 분할, 단독 세션은 한 칸'
dragdrop 세션2 "$(row 세션1)" 0.5 0.5
check '다시 묶음 [세션1, 세션2]' '[[ $(gnames) == "세션1+세션2" ]]'
dragdrop 세션3 "$(ghead)" 0.5 0.5
js "[...document.querySelectorAll('.sess-wrap')].find(r=>r.querySelector('.sess-name').textContent==='세션5').querySelector('.sess').click()" >/dev/null; sleep 2
check '단독 세션을 누르면 한 칸' '[[ $(order) == "세션5" ]]'
js "document.querySelector('.sess-group-head').click()" >/dev/null; sleep 2
check '묶음을 누르면 묶인 개수(3)만큼 분할' '[[ $(order) == "세션1,세션2,세션3" ]]'
js "[...document.querySelectorAll('[data-member]')].find(r=>r.querySelector('.sess-name').textContent==='세션2').querySelector('.sess').click()" >/dev/null; sleep 2
check '멤버를 누르면 같은 분할에서 그 세션이 초점' '[[ $(order) == "세션1,세션2,세션3" && $(js "document.querySelector(\".pane.focused .name\")?.textContent" | tr -d \") == 세션2 ]]'
shot 06-click

echo '== 셸 종류가 달라도 묶인다(cmd + PowerShell + WSL tmux)'
new_session pb PS세션 powershell
new_session pb WSL세션 wsl
check '셸이 다른 세션이 만들어짐' '[[ $(sessions_in_state) == *"B세션,PS세션,WSL세션" ]]'
dragdrop PS세션 "$(row B세션)" 0.5 0.5
dragdrop WSL세션 "[...document.querySelectorAll('.sess-group-head')].pop()" 0.5 0.5
kind() { js "[...document.querySelectorAll('[data-member],[data-sess]')].find(r=>r.querySelector('.sess-name')?.textContent==='$1')?.querySelector('.sess-kind')?.textContent??''" | tr -d '"'; }
echo "  (종류 표시: PS=[$(kind PS세션)] WSL=[$(kind WSL세션)])"
check '세션 종류 표시: 셸 종류와 tmux 여부' '[[ $(kind PS세션) == *PowerShell* && $(kind WSL세션) == *tmux* ]]'
check '셸이 다른 세 세션이 한 묶음' '[[ $(gnames) == "세션1+세션2+세션3|B세션+PS세션+WSL세션" ]]'
check '세 셸이 3분할로 열림' '[[ $(order) == "B세션,PS세션,WSL세션" ]]'
check '세 셸 모두 실행 중' '[[ $(dot B세션) == *running* && $(dot PS세션) == *running* && $(dot WSL세션) == *running* ]]'
shot 06b-mixed

echo '== 재시작해도 묶음이 남음'
close_app
launch
check '재시작 뒤 묶음 유지' '[[ $(gnames) == "세션1+세션2+세션3|B세션+PS세션+WSL세션" ]]'
check '재시작 뒤 사이드바에도 묶음 카드' '[[ $(js "String(document.querySelectorAll(\".sess-group\").length)" | tr -d \") == 2 ]]'

echo '== 꺼져 있던 세션이 든 묶음을 열면 그 세션들이 시작됨'
check '재시작 직후 묶음 멤버는 꺼져 있음' '[[ $(dot 세션1) == *idle* && $(dot 세션2) == *idle* && $(dot 세션3) == *idle* ]]'
js "document.querySelectorAll('.sess-group-head')[0].click()" >/dev/null; sleep 4
check '묶음을 열면 꺼져 있던 세 세션이 모두 시작됨' '[[ $(dot 세션1) == *running* && $(dot 세션2) == *running* && $(dot 세션3) == *running* ]]'
check '아직 열지 않은 다른 묶음은 그대로 꺼져 있음' '[[ $(dot PS세션) == *idle* ]]'
js "document.querySelectorAll('.sess-group-head')[1].click()" >/dev/null; sleep 5
check '셸이 다른 묶음도 열면 모두 시작' '[[ $(dot B세션) == *running* && $(dot PS세션) == *running* && $(dot WSL세션) == *running* ]]'

echo '== 묶음 이름 바꾸기'
button '묶음 1 묶음 이름 바꾸기'; sleep 1
ab fill 'input[aria-label="묶음 1 이름"]' '검증팀' >/dev/null; ab press Enter >/dev/null; sleep 2
check '묶음 이름이 저장 파일에 바뀜' '[[ $(saved "s.groups.map(g=>g.name).join(\"|\")") == "검증팀|묶음 2" ]]'
check '사이드바 머리글도 새 이름' '[[ $(js "document.querySelector(\".sess-group-name\")?.textContent" | tr -d \") == 검증팀 ]]'
check '이름만 바뀌고 멤버·순서는 그대로' '[[ $(gnames) == "세션1+세션2+세션3|B세션+PS세션+WSL세션" ]]'

echo '== 묶음 전체 삭제는 안내 문구, 개별 삭제는 따로'
button '검증팀 묶음 삭제'; sleep 1
check '안내 문구' '[[ $(js "document.querySelector(\"dialog[open]\")?.innerText??\"\"" | tr -d \") == *"묶여져 있는 세션 모두 삭제됩니다."* ]]'
button '취소'; sleep 1
check '취소하면 그대로' '[[ $(gnames) == "세션1+세션2+세션3|B세션+PS세션+WSL세션" ]]'
button '세션3 세션 삭제'; sleep 1; button '삭제'; sleep 2
check '개별 삭제: 묶음에서 빠지고 2개는 유지' '[[ $(gnames) == "세션1+세션2|B세션+PS세션+WSL세션" ]]'
button '검증팀 묶음 삭제'; sleep 1; button '삭제'; sleep 3
check '묶음 삭제: 그 묶음의 세션만 지워짐' '[[ $(gnames) == "B세션+PS세션+WSL세션" && $(sessions_in_state) == "세션4,세션5,B세션,PS세션,WSL세션" ]]'
button '묶음 2 묶음 삭제'; sleep 1; button '삭제'
for _ in $(seq 20); do [[ -z $(gnames) ]] && break; sleep 1; done # tmux 정리가 느릴 수 있다
echo "  (삭제 뒤 상태: 묶음=[$(gnames)] 세션=[$(sessions_in_state)])"
check '셸이 다른 묶음 삭제: 세션이 모두 지워짐' '[[ -z $(gnames) && $(sessions_in_state) == "세션4,세션5" ]]'
shot 07-deleted
check '화면 오류 없음(끝)' '[[ -z $(ab errors) ]]'
close_app
echo "screenshots: $OUT"
if [ -z "$FAILED" ]; then echo '=== 모두 통과'; else echo '=== 실패 있음'; exit 1; fi
