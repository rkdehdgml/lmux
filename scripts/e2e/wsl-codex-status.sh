#!/usr/bin/env bash
# WSL Codex 상태 점 확인: 실제 WSL Codex(tmux pane)에 말을 걸어 사이드바 점이 작업 중 → 완료로 바뀌는지, 앱을 닫았다 다시 열어도
# (Codex는 tmux에서 살아남는다) 다시 말을 걸면 점이 바뀌는지 본다. Codex는 훅이 아니라 화면 글자로 상태를 읽는다(D94: 재시작 뒤 쉬는 Codex는 완료로 보임).
# Git Bash에서 실행. 필요: agent-browser, node, 테스트 전용 앱 ID 빌드(E2E_TARGET), WSL Ubuntu(tmux·socat·로그인된 codex).
# 말을 거는 일은 두 번(짧은 답) 구독 한도를 아주 조금 쓴다. 사용자의 Lmux는 건드리지 않는다.
cd "$(dirname "$0")"
export OUT="${OUT:-${TMPDIR:-/tmp}/lmux-e2e}/wsl-codex-status"
rm -rf "$OUT"; mkdir -p "$OUT/data" "$OUT/work"
[[ -n $E2E_TARGET ]] || { echo "E2E_TARGET이 필요해요(테스트 전용 앱 ID 빌드 폴더)" >&2; exit 2; }
EXE="$E2E_TARGET/release/Lmux.exe"
[[ -f $EXE ]] || { echo "실행 파일이 없어요: $EXE" >&2; exit 2; }
[[ $(cygpath -w "$EXE") == *"\AppData\Local\Lmux\\"* ]] && { echo "설치된 Lmux는 쓰지 않아요" >&2; exit 2; }
CTL="$(cygpath -w "$E2E_TARGET/release/lmuxctl.exe")"
CLEAN=$(env | grep -oE '^(CLAUDE[A-Z_]*|AI_AGENT|CODEX_COMPANION[A-Z_]*|LMUX_SESSION_ID|LMUX_CLI)' | sed 's/^/-u /' | tr '
' ' ')
DISTRO="${DISTRO:-Ubuntu}"
S=lmux-e2e-wslcodex
PORT=9343
ab() { agent-browser --session $S "$@"; }
js() { ab eval "$1"; }
button() { ab find role button click --name "$1" --exact >/dev/null; }
check() { if eval "$2"; then echo "PASS $1"; else echo "FAIL $1"; FAILED=1; fi; }
saved() { node -pe "const s=require(process.argv[1]); $1" "$(cygpath -w "$OUT/data/state.json")"; }
tmx() { wsl.exe -d "$DISTRO" --exec tmux "$@" | tr -d '\r'; }
ctl() { env $CLEAN LMUX_DATA_DIR="$(cygpath -w "$OUT/data")" "$CTL" "$@"; }
EXE_WIN="$(cygpath -w "$EXE")"; export EXE_WIN
mypid() { powershell -NoProfile -Command '(Get-Process Lmux -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $env:EXE_WIN } | Select-Object -First 1).Id' | tr -d '\r'; }
[[ -z $(mypid) ]] || { echo "이미 실행 중인 같은 실행 파일이 있어요. 닫지 않고 중단해요" >&2; exit 2; }
launch() {
  env $CLEAN LMUX_DATA_DIR="$(cygpath -w "$OUT/data")" \
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=$PORT" "$EXE" >>"$OUT/app.log" 2>&1 &
  sleep 8
  ab --cdp $PORT snapshot -i >/dev/null
}
close_app() {
  local pid; pid=$(mypid); [[ -n $pid ]] || return 0
  powershell -NoProfile -Command "\$p = Get-Process -Id $pid; [void]\$p.CloseMainWindow(); if (-not \$p.WaitForExit(15000)) { Stop-Process -Id $pid -Force }"
  sleep 3
}
cleanup() { close_app; [[ -n $TMUXNAME ]] && tmx kill-session -t "=$TMUXNAME" >/dev/null 2>&1; }
trap cleanup EXIT
dotclass() { js "(document.querySelector('.sess-wrap .dot')||{}).className||'none'" | tr -d '"'; }
# 점 클래스에 `$1`이 들어갈 때까지 `$2`초 기다린다.
# 짧은 답은 "작업 중"이 1초도 안 보일 수 있어 0.3초 간격으로 보고, 본 점 변화를 $OUT/dots.log에 남긴다.
wait_dot() { local i d last=; for ((i=0;i<$2*3;i++)); do d=$(dotclass); [[ $d != "$last" ]] && { echo "$(date +%T) $1 $d" >> "$OUT/dots.log"; last=$d; }; [[ $d == *$1* ]] && return 0; sleep 0.3; done; return 1; }
click_term() { local xy; xy=$(js "(()=>{const r=document.querySelector('.xterm').getBoundingClientRect(); return Math.round(r.x+r.width*0.5)+' '+Math.round(r.y+r.height*0.5)})()" | tr -d '"'); ab mouse move $xy >/dev/null; ab mouse down >/dev/null; ab mouse up >/dev/null; sleep 1; }
say() { click_term; ab keyboard type "$1" >/dev/null; ab press Enter >/dev/null; }
screen() { ctl screen "$SID" --lines 40 2>&1; }

echo '== 1) WSL에서 Codex 세션을 연다'
launch
button '프로젝트 추가'; sleep 1
ab fill '#np-path' "$(cygpath -w "$OUT/work")" >/dev/null; sleep 1
button '추가하고 세션 열기'; sleep 1
ab fill '#ns-name' wslcodex >/dev/null
js "[...document.querySelectorAll('.segment')].find(l => l.textContent.trim().toLowerCase().startsWith('wsl')).querySelector('input').click()" >/dev/null
ab select '#ns-agent' codex >/dev/null
button '세션 열기'; sleep 14
SID=$(saved "s.sessions[0].id"); TMUXNAME=$(saved "s.sessions[0].tmuxSessionName||''")
echo "session=$SID tmux=$TMUXNAME"
screen > "$OUT/first-screen.txt"
# 처음 여는 폴더의 신뢰 확인이면 Codex는 기본 선택이 "Yes"라 Enter만 누른다.
if grep -qi "trust" "$OUT/first-screen.txt"; then click_term; ab press Enter >/dev/null; sleep 8; fi
check 'WSL의 codex가 떠 있음(tmux)' '[[ $(tmx list-panes -a -F "#{session_name} #{pane_current_command}" | grep -c "^$TMUXNAME codex") -ge 1 ]]'

echo '== 2) 말을 걸면 점이 작업 중 → 완료'
say "1부터 40까지 한 줄에 하나씩 천천히 세어 써줘"
check '점이 작업 중으로 바뀜(60초 안)' 'wait_dot working 60'
check '끝나면 점이 완료로 바뀜(120초 안)' 'wait_dot done 120'

echo '== 3) 앱을 닫고 다시 연다(codex는 tmux에서 살아남음)'
# 같은 pane의 같은 프로세스가 살아남았는지(새 codex가 정상 동작해 통과하는 일을 막는다) 앞뒤로 비교한다.
PANE=$(saved "s.sessions[0].tmuxPaneId||''")
PANEPID1=$(tmx display -p -t "$PANE" '#{pane_pid}')
close_app
check '테스트 인스턴스가 닫힘' '[[ -z $(mypid) ]]'
check '앱을 닫아도 WSL의 codex는 살아 있음' '[[ $(tmx list-panes -a -F "#{session_name} #{pane_current_command}" | grep -c "^$TMUXNAME codex") -ge 1 ]]'
# 대조 시험: SIMULATE_OLD_UNUSED=1이면 재시작 사이에 포트·비밀값 기록을 지워 옛 동작(앱을 켤 때마다 주소가 바뀜)을 흉내 낸다. 이때는 실패해야 한다.
[[ -n $SIMULATE_OLD_UNUSED ]] && rm -f "$OUT/data/hook-port" "$OUT/data/hook-secret"
launch
sleep 10
check '재시작 뒤에도 같은 pane·같은 셸 프로세스(새로 만들어지지 않음)' '[[ $(saved "s.sessions[0].tmuxPaneId||\"\"") == "$PANE" && $(tmx display -p -t "$PANE" "#{pane_pid}") == "$PANEPID1" && -n $PANEPID1 ]]'
check '재시작 뒤에도 그 pane 안에서 codex가 돌고 있음' '[[ $(tmx display -p -t "$PANE" "#{pane_current_command}") == codex ]]'

check '재시작 직후(말 걸기 전)에도 대화가 있으면 완료 점(30초 안)' 'wait_dot done 30'

echo '== 4) 다시 열린 뒤 말을 걸어도 점이 바뀜'
say "41부터 80까지 한 줄에 하나씩 천천히 세어 써줘"
check '재시작 뒤에도 점이 작업 중으로 바뀜(60초 안)' 'wait_dot working 60'
check '재시작 뒤에도 끝나면 점이 완료로 바뀜(120초 안)' 'wait_dot done 120'
screen > "$OUT/after-restart.txt"

close_app
echo "결과 파일: $OUT"
if [ -z "$FAILED" ]; then echo '=== 모두 통과'; else echo '=== 실패 있음'; exit 1; fi
