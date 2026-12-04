#!/usr/bin/env bash
# WSL tmux 창 크기 확인: 같은 창이 다른 tmux 세션(WSLmux의 `new-session -t`)에 연결돼 있고 창이 엉뚱한 크기(181x40)로 남은 채
# 앱을 닫았다 다시 열어도, tmux 창 너비가 화면(xterm)의 열 수로 맞춰지는지 본다. Git Bash에서 실행.
# 필요: agent-browser, node, 테스트 전용 앱 ID 빌드(E2E_TARGET, resume.sh 머리말 참고), WSL Ubuntu(tmux·socat).
# 사용자의 Lmux는 건드리지 않는다(임시 데이터 폴더·별도 포트 9336·이 스크립트가 띄운 PID만 닫음). tmux는 이 시험이 만든 세션만 만진다.
cd "$(dirname "$0")"
export OUT="${OUT:-${TMPDIR:-/tmp}/lmux-e2e}/wsl-grouped"
rm -rf "$OUT"; mkdir -p "$OUT/data" "$OUT/pa"
[[ -n $E2E_TARGET ]] || { echo "E2E_TARGET이 필요해요(테스트 전용 앱 ID 빌드 폴더)" >&2; exit 2; }
EXE="$E2E_TARGET/release/Lmux.exe"
[[ -f $EXE ]] || { echo "실행 파일이 없어요: $EXE" >&2; exit 2; }
[[ $(cygpath -w "$EXE") == *"\AppData\Local\Lmux\\"* ]] && { echo "설치된 Lmux는 쓰지 않아요" >&2; exit 2; }
CLEAN=$(env | grep -oE '^(CLAUDE[A-Z_]*|AI_AGENT|CODEX_COMPANION[A-Z_]*|LMUX_SESSION_ID|LMUX_CLI)' | sed 's/^/-u /' | tr '
' ' ')
DISTRO="${DISTRO:-Ubuntu}"
S=lmux-e2e-wslgrp
PORT=9336
ab() { agent-browser --session $S "$@"; }
js() { ab eval "$1"; }
button() { ab find role button click --name "$1" --exact >/dev/null; }
check() { if eval "$2"; then echo "PASS $1"; else echo "FAIL $1"; FAILED=1; fi; }
saved() { node -pe "const s=require(process.argv[1]); $1" "$(cygpath -w "$OUT/data/state.json")"; }
tmx() { wsl.exe -d "$DISTRO" --exec tmux "$@" | tr -d '\r'; }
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
# 화면의 xterm 열 수: 화면 너비 ÷ 칸 너비. WebGL 렌더러에는 측정 요소가 없어, 설정의 터미널 글꼴·크기로 칸 너비를 재고
# 소수점은 내린다(xterm은 장치 픽셀 정수로 칸을 만든다). 결과가 나누어떨어지지 않으면 어긋나므로 허용 오차 ±1로 비교한다.
xterm_cols() {
  js "window.__TAURI_INTERNALS__.invoke('get_settings').then(async s=>{const fam='\"'+(s.terminalFont==='JetBrains Mono'?'JetBrains Mono Variable':s.terminalFont)+'\"';await document.fonts.load(s.terminalFontSize+'px '+fam);const c=document.createElement('canvas').getContext('2d');c.font=s.terminalFontSize+'px '+fam+', monospace';return Math.round(document.querySelector('.xterm-screen').getBoundingClientRect().width/Math.floor(c.measureText('W').width*devicePixelRatio)*devicePixelRatio)})" | tr -d '"'
}
cleanup() {
  close_app
  [[ -n $LINKED ]] && tmx kill-session -t "=$LINKED" >/dev/null 2>&1
  [[ -n $TMUXNAME ]] && tmx kill-session -t "=$TMUXNAME" >/dev/null 2>&1
}
trap cleanup EXIT

echo '== 1) WSL 세션 하나를 만든다'
launch
button '프로젝트 추가'; sleep 1
ab fill '#np-path' "$(cygpath -w "$OUT/pa")" >/dev/null; sleep 1
button '추가하고 세션 열기'; sleep 1
ab fill '#ns-name' wslgrp >/dev/null
js "[...document.querySelectorAll('.segment')].find(l => l.textContent.trim().toLowerCase().startsWith('wsl')).querySelector('input').click()" >/dev/null
ab select '#ns-agent' none >/dev/null
button '세션 열기'; sleep 12
PANE=$(saved "s.sessions[0].tmuxPaneId||''"); TMUXNAME=$(saved "s.sessions[0].tmuxSessionName||''")
echo "pane=$PANE tmux=$TMUXNAME"
check 'tmux pane이 세션 기록에 있음' '[[ -n $PANE && -n $TMUXNAME ]]'
COLS1=$(xterm_cols); W1=$(tmx display -p -t "$PANE" '#{window_width}')
echo "첫 실행: xterm=$COLS1 tmux=$W1"
check '처음에는 tmux 너비가 xterm 열 수와 같음(±1)' '(( W1 >= COLS1-1 && W1 <= COLS1+1 ))'

echo '== 2) WSLmux처럼 연결 세션을 붙이고 창을 엉뚱한 크기로 만든 뒤 앱을 닫는다'
LINKED="e2e-linked-$$"
tmx new-session -d -t "$TMUXNAME" -s "$LINKED" -x 181 -y 40
tmx resize-window -t "$PANE" -x 181 -y 40
check '재현 조건: pane에서 보이는 세션 이름이 연결 세션' '[[ $(tmx display -p -t "$PANE" "#{session_name}") == "$LINKED" ]]'
check '재현 조건: 창이 181 너비로 남음' '[[ $(tmx display -p -t "$PANE" "#{window_width}") == 181 ]]'
close_app
check '테스트 인스턴스가 닫힘' '[[ -z $(mypid) ]]'
check '닫아도 pane은 살아 있음' '[[ $(tmx display -p -t "$PANE" "#{pane_dead}") == 0 ]]'

echo '== 3) 다시 연다(재시작과 같은 경로)'
launch
sleep 10
COLS2=$(xterm_cols); W2=$(tmx display -p -t "$PANE" '#{window_width}'); H2=$(tmx display -p -t "$PANE" '#{window_height}')
echo "재시작 뒤: xterm=$COLS2 tmux=${W2}x${H2}"
check '재시작 뒤 tmux 너비가 xterm 열 수와 같음(±1)' '(( W2 >= COLS2-1 && W2 <= COLS2+1 ))'
check '재시작 뒤 너비가 181로 남지 않음' '[[ $W2 != 181 ]]'
ab screenshot "$(cygpath -w "$OUT/after-restart.png")" >/dev/null 2>&1

close_app
echo "결과 파일: $OUT"
if [ -z "$FAILED" ]; then echo '=== 모두 통과'; else echo '=== 실패 있음'; exit 1; fi
