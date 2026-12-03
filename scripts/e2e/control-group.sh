#!/usr/bin/env bash
# lmuxctl 묶음 확인: 같은 묶음 Codex가 묶음 밖 Codex보다 먼저 지시를 받고, sessions에 [같은 묶음]이 표시되는지. 가짜 Codex 사용. Git Bash에서 실행.
# 필요: agent-browser, node, 테스트 전용 앱 ID 빌드(E2E_TARGET, resume.sh 머리말 참고).
# 임시 데이터 폴더·임시 프로젝트·별도 디버그 포트(9337)만 쓴다. 사용자의 Lmux는 건드리지 않는다(창은 이 스크립트가 띄운 PID로만 닫는다).
cd "$(dirname "$0")"
ROOT="$(cd ../.. && pwd)"
export OUT="${OUT:-${TMPDIR:-/tmp}/lmux-e2e}/ctl-group"
rm -rf "$OUT"; mkdir -p "$OUT/data" "$OUT/pa"
[[ -n $E2E_TARGET ]] || { echo "E2E_TARGET이 필요해요(테스트 전용 앱 ID 빌드 폴더)" >&2; exit 2; }
EXE="$E2E_TARGET/release/Lmux.exe"
[[ -f $EXE ]] || { echo "실행 파일이 없어요: $EXE" >&2; exit 2; }
[[ $(cygpath -w "$EXE") == *"\AppData\Local\Lmux\\"* ]] && { echo "설치된 Lmux는 쓰지 않아요" >&2; exit 2; }
CLEAN=$(env | grep -oE '^(CLAUDE[A-Z_]*|AI_AGENT|CODEX_COMPANION[A-Z_]*|LMUX_SESSION_ID|LMUX_CLI)' | sed 's/^/-u /' | tr '
' ' ')
S=lmux-e2e-ctlgroup
PORT=9339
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
  button "$1 새 세션"; sleep 1
  ab fill '#ns-name' "$2" >/dev/null
  js "[...document.querySelectorAll('.segment')].find(l => l.textContent.trim().toLowerCase().startsWith('${3:-cmd}')).querySelector('input').click()" >/dev/null
  ab select '#ns-agent' none >/dev/null
  button '세션 열기'; sleep 3
}

# 가짜 codex를 PATH 앞에 둔다(세션이 이것을 codex로 실행한다).
mkdir -p "$OUT/bin"
printf '@echo off\r\nnode "%s" %%*\r\n' "$(cygpath -w "$PWD/fake-codex.cjs")" > "$OUT/bin/codex.cmd"
export PATH="$OUT/bin:$PATH"
CTL="$(cygpath -w "$E2E_TARGET/release/lmuxctl.exe")"
agent_session() { # 이름, 에이전트, 셸 이름 앞부분(기본 cmd)
  button "pa 새 세션"; sleep 1
  ab fill '#ns-name' "$1" >/dev/null
  js "[...document.querySelectorAll('.segment')].find(l => l.textContent.trim().toLowerCase().startsWith('${3:-cmd}')).querySelector('input').click()" >/dev/null
  ab select '#ns-agent' "$2" >/dev/null
  button '세션 열기'; sleep 4
}
sid() { saved "s.sessions.find(x=>x.name==='$1').id"; }

echo '== 준비: 프로젝트 하나, 호출자(셸)·묶음 안 Codex·묶음 밖 Codex'
launch
button '프로젝트 추가'; sleep 1
ab fill '#np-path' "$(cygpath -w "$OUT/pa")" >/dev/null; sleep 1
button '추가하고 세션 열기'; sleep 1; button '닫기'; sleep 1
agent_session 호출자 none
agent_session 안Codex codex
agent_session 밖Codex codex
CALLER=$(sid 호출자); IN=$(sid 안Codex); OUTC=$(sid 밖Codex)
check '세션 셋 생성' '[[ -n $CALLER && -n $IN && -n $OUTC ]]'
ctl() { env LMUX_DATA_DIR="$(cygpath -w "$OUT/data")" LMUX_SESSION_ID="$CALLER" "$CTL" "$@"; }

echo '== 묶기 전: 종류 이름이 모호함'
ctl send codex "묶기 전" > "$OUT/b0.txt" 2>&1; RC=$?
check '묶음이 없으면 Codex가 둘이라 거절(1)이고 두 id가 후보로 나옴' '[[ $RC == 1 && $(cat "$OUT/b0.txt") == *"$IN"* && $(cat "$OUT/b0.txt") == *"$OUTC"* ]]'
ctl sessions > "$OUT/s0.txt"
check '묶음 표시가 없음' '! grep -q "묶음" "$OUT/s0.txt"'

echo '== 호출자와 안Codex를 묶음'
dragdrop 안Codex "$(row 호출자)" 0.5 0.5
# 끌기가 가끔 첫 시도에 묶음이 안 만들어지는 것이 관찰됐다(원인 미확정). 숨기지 않고 알린 뒤 한 번만 다시 한다.
[[ -n $(gnames) ]] || { echo "NOTE 첫 끌기에 묶음이 안 만들어져 한 번 다시 시도"; dragdrop 안Codex "$(row 호출자)" 0.5 0.5; }
check '묶음 [호출자, 안Codex]' '[[ $(gnames) == "호출자+안Codex" || $(gnames) == "안Codex+호출자" ]]'
ctl wait "$IN" --idle 2 --timeout 40 >/dev/null; ctl wait "$OUTC" --idle 2 --timeout 40 >/dev/null
ctl sessions > "$OUT/s1.txt"; cat "$OUT/s1.txt"
check 'sessions: 안Codex에 [같은 묶음]' 'grep "안Codex" "$OUT/s1.txt" | grep -q "\[같은 묶음"'
check 'sessions: 묶음 밖 Codex에는 표시 없음' '! grep "밖Codex" "$OUT/s1.txt" | grep -q "묶음"'
ctl sessions --json > "$OUT/s1.json"
check 'JSON: 안Codex sameGroup=true, 밖Codex는 group 키 없음' '[[ $(node -pe "const l=JSON.parse(require(\"fs\").readFileSync(process.argv[1],\"utf8\"));const a=l.find(x=>x.id===process.argv[2]),b=l.find(x=>x.id===process.argv[3]);String(a.sameGroup===true&&typeof a.group===\"string\"&&b.sameGroup===false&&!(\"group\" in b))" "$(cygpath -w "$OUT/s1.json")" "$IN" "$OUTC") == true ]]'

echo '== 종류 이름 codex는 묶음 안으로'
check '묶은 뒤에도 두 Codex가 모두 실행 중(우연한 통과 방지)' '[[ $(ctl sessions | grep -c "codex.*\(idle\|working\)") == 2 ]]'
ctl send codex "묶음 안으로 가라" > "$OUT/b1.txt" 2>&1; RC=$?
check 'send codex 성공' '[[ $RC == 0 ]]'
sleep 1
check '안Codex가 받음' 'grep -q "묶음 안으로 가라" "$OUT/pa/received-$IN.txt"'
check '밖Codex는 받지 않음' '! grep -qs "묶음 안으로 가라" "$OUT/pa/received-$OUTC.txt"'
ctl screen codex --lines 5 >/dev/null 2>&1
check 'screen codex도 오류 없이 풀림' '[[ $? == 0 ]]'

echo '== WSL 세션에서도 호출자를 알고 묶음 안 Codex로 보냄'
agent_session 호출자W none wsl; sleep 6
WID=$(sid 호출자W)
check 'WSL 세션 생성' '[[ -n $WID ]]'
dragdrop 호출자W "$(ghead)" 0.5 0.5
check '묶음에 WSL 세션이 붙음(3개)' '[[ $(gnames) == *호출자W* ]]'
WI=$(order | tr "," "\n" | grep -n "^호출자W$" | cut -d: -f1)
WI=$((WI - 1))
click_in_pane() { local xy; xy=$(at "document.querySelector('[data-pane=\"$1\"] .xterm')" 0.5 0.5); ab mouse move $xy >/dev/null; ab mouse down >/dev/null; ab mouse up >/dev/null; sleep 1; }
type_line() { ab keyboard type "$1" >/dev/null; ab press Enter >/dev/null; sleep 2; }
click_in_pane "$WI"
# 이 시험 앱의 데이터 폴더를 WSL 쪽 lmuxctl.exe에도 알려 준다(안 그러면 사용자의 실제 Lmux에 붙는다).
DATA_WIN="$(cygpath -w "$OUT/data")"
type_line "export LMUX_DATA_DIR=$(printf '%q' "$DATA_WIN"); export WSLENV=\"\$WSLENV:LMUX_DATA_DIR\""
type_line 'echo "id=$LMUX_SESSION_ID" > wsl-env.txt; "$LMUX_CLI" sessions > wsl-list.txt 2>&1; "$LMUX_CLI" sessions --json > wsl-list.json 2>&1'
for _ in $(seq 20); do [[ -s "$OUT/pa/wsl-list.json" ]] && break; sleep 1; done
# 시험 앱에 붙었고 묶음 판정이 기대와 같을 때만 지시를 보낸다(데이터 폴더 전달이 실패해 사용자의 실제 Lmux에 붙으면 보내지 않는다).
SAFE=$(node -pe "try{const l=JSON.parse(require('fs').readFileSync(process.argv[1],'utf8'));const w=l.find(x=>x.id===process.argv[2]),i=l.find(x=>x.id===process.argv[3]),o=l.find(x=>x.id===process.argv[4]);String(!!(w&&w.isSelf&&i&&i.sameGroup&&i.running&&o&&!o.sameGroup&&o.running))}catch(e){'false'}" "$(cygpath -w "$OUT/pa/wsl-list.json")" "$WID" "$IN" "$OUTC")
check 'WSL에서 부른 lmuxctl이 시험 앱에 붙고 호출자·묶음 판정이 맞으며 두 Codex가 실행 중' '[[ $SAFE == true ]]'
if [[ $SAFE == true ]]; then
  type_line '"$LMUX_CLI" send codex "WSL에서 보냄" > wsl-send.txt 2>&1'
  for _ in $(seq 20); do [[ -s "$OUT/pa/wsl-send.txt" ]] && break; sleep 1; done
fi
check 'WSL 셸에 LMUX_SESSION_ID가 들어 있음' '[[ $(tr -d "\r\n" < "$OUT/pa/wsl-env.txt") == "id=$WID" ]]'
check 'WSL에서 lmuxctl sessions가 (나)와 [같은 묶음]을 표시' 'grep "호출자W" "$OUT/pa/wsl-list.txt" | grep -q "(나)" && grep "안Codex" "$OUT/pa/wsl-list.txt" | grep -q "\[같은 묶음"'
sleep 1
check 'WSL에서 보낸 지시를 묶음 안 Codex가 받음' 'grep -q "WSL에서 보냄" "$OUT/pa/received-$IN.txt"'
check 'WSL에서 보낸 지시를 묶음 밖 Codex는 받지 않음' '! grep -qs "WSL에서 보냄" "$OUT/pa/received-$OUTC.txt"'
echo '== 묶음 안 Codex가 끝나면 밖 Codex로 우회하지 않고 거절(셸만 남은 상태는 상태 불명으로 거절, 프로세스 종료의 409는 단위 테스트)'
ctl wait "$IN" --idle 2 --timeout 40 >/dev/null
ctl send "$IN" "EXITNOW" --wait 60 > "$OUT/b2x.txt" 2>&1; RC=$?; sleep 4
check 'EXITNOW가 안Codex에 전달됨' '[[ $RC == 0 ]] && grep -q EXITNOW "$OUT/pa/received-$IN.txt"'
ctl sessions --json > "$OUT/s2.json"
check '안Codex는 셸만 남아 running·unknown이고 밖Codex는 idle' '[[ $(node -pe "const l=JSON.parse(require(\"fs\").readFileSync(process.argv[1],\"utf8\"));String(l.find(x=>x.id===process.argv[2]).running===true&&l.find(x=>x.id===process.argv[2]).state===\"unknown\"&&l.find(x=>x.id===process.argv[3]).state===\"idle\")" "$(cygpath -w "$OUT/s2.json")" "$IN" "$OUTC") == true ]]'
ctl send codex "멈춘 뒤" > "$OUT/b2.txt" 2>&1; RC=$?
check '묶음 안 Codex가 끝난 뒤 send codex는 상태 불명으로 거절(1)' '[[ $RC == 1 && $(cat "$OUT/b2.txt") == *"상태를 알 수 없"* ]]'
check '밖Codex로 우회하지 않음' '! grep -qs "멈춘 뒤" "$OUT/pa/received-$OUTC.txt"'
check '화면 오류 없음' '[[ -z $(ab errors) ]]'
shot 99-end

close_app
[[ -z $FAILED ]] && echo "모두 통과" || { echo "실패 있음"; exit 1; }
