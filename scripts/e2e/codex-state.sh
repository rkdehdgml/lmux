#!/usr/bin/env bash
# Codex 세션의 사이드바 점 확인: 가짜 Codex(fake-codex.cjs)가 "Working (… esc to interrupt)"를 그리는 동안 파란 작업 중 점,
# 승인 질문이면 승인 대기 점(승인 단추 없음), 끝나면 완료 점이 되는지 본다. Git Bash에서 실행.
# 필요: agent-browser, node, 테스트 전용 앱 ID 빌드(E2E_TARGET). 사용자의 Lmux·계정은 건드리지 않는다.
cd "$(dirname "$0")"
export OUT="${OUT:-${TMPDIR:-/tmp}/lmux-e2e}/codex-state"
rm -rf "$OUT"; mkdir -p "$OUT/data" "$OUT/pa" "$OUT/bin" "$OUT/home/AppData/Local" "$OUT/home/AppData/Roaming" "$OUT/home/.codex"
[[ -n $E2E_TARGET ]] || { echo "E2E_TARGET이 필요해요(테스트 전용 앱 ID 빌드 폴더)" >&2; exit 2; }
EXE="$E2E_TARGET/release/Lmux.exe"
[[ -f $EXE ]] || { echo "실행 파일이 없어요: $EXE" >&2; exit 2; }
[[ $(cygpath -w "$EXE") == *"\AppData\Local\Lmux\\"* ]] && { echo "설치된 Lmux는 쓰지 않아요" >&2; exit 2; }
CLEAN=$(env | grep -oE '^(CLAUDE[A-Z_]*|AI_AGENT|CODEX_COMPANION[A-Z_]*|LMUX_SESSION_ID|LMUX_CLI)' | sed 's/^/-u /' | tr '
' ' ')
S=lmux-e2e-cxstate
PORT=9342
ab() { agent-browser --session $S "$@"; }
js() { ab eval "$1"; }
button() { ab find role button click --name "$1" --exact >/dev/null; }
check() { if eval "$2"; then echo "PASS $1"; else echo "FAIL $1"; FAILED=1; fi; }
EXE_WIN="$(cygpath -w "$EXE")"; export EXE_WIN
mypid() { powershell -NoProfile -Command '(Get-Process Lmux -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $env:EXE_WIN } | Select-Object -First 1).Id' | tr -d '\r'; }
[[ -z $(mypid) ]] || { echo "이미 실행 중인 같은 실행 파일이 있어요. 닫지 않고 중단해요" >&2; exit 2; }
close_app() {
  local pid; pid=$(mypid); [[ -n $pid ]] || return 0
  powershell -NoProfile -Command "\$p = Get-Process -Id $pid; [void]\$p.CloseMainWindow(); if (-not \$p.WaitForExit(15000)) { Stop-Process -Id $pid -Force }"
  sleep 2
}
# 가짜 Codex를 PATH 맨 앞에 둔다(진짜 codex.ps1보다 먼저 잡힌다).
printf '@echo off\r\nnode "%s" %%*\r\n' "$(cygpath -w "$PWD/fake-codex.cjs")" > "$OUT/bin/codex.cmd"
export PATH="$OUT/bin:$PATH"
env $CLEAN CODEX_HOME="$(cygpath -w "$OUT/home/.codex")" LMUX_DATA_DIR="$(cygpath -w "$OUT/data")" \
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=$PORT" "$EXE" >>"$OUT/app.log" 2>&1 &
sleep 6
ab --cdp $PORT snapshot -i >/dev/null
js "window.__TAURI_INTERNALS__.invoke('get_settings').then(s=>window.__TAURI_INTERNALS__.invoke('save_settings',{settings:{...s,minimizeToTray:false,restoreSessions:false}}))" >/dev/null; sleep 1
button '프로젝트 추가'; sleep 1
ab fill '#np-path' "$(cygpath -w "$OUT/pa")" >/dev/null; sleep 1
button '추가하고 세션 열기'; sleep 1
ab fill '#ns-name' cx >/dev/null
# PowerShell은 PATH를 다시 만들어 진짜 codex가 먼저 잡히므로 cmd 세션을 쓴다(control-group.sh와 같다).
js "[...document.querySelectorAll('.segment')].find(l => l.textContent.trim().toLowerCase().startsWith('cmd')).querySelector('input').click()" >/dev/null
ab select '#ns-agent' codex >/dev/null
button '세션 열기'; sleep 6

dot() { js "(()=>{const d=[...document.querySelectorAll('.sess-wrap')].find(r=>r.querySelector('.sess-name')?.textContent==='cx')?.querySelector('.dot');return d?d.className+' '+getComputedStyle(d).backgroundColor:'none'})()" | tr -d '"'; }
approve_buttons() { js "document.querySelectorAll('.approve-row').length" | tr -d '"'; }
until_ok() { local i; for i in $(seq 15); do eval "$1" && return 0; sleep 0.5; done; return 1; }
CTL="$(cygpath -w "$E2E_TARGET/release/lmuxctl.exe")"
SID=""
screen() { [[ -n $SID ]] || SID=$(node -pe "require(process.argv[1]).sessions[0].id" "$(cygpath -w "$OUT/data/state.json")"); env LMUX_DATA_DIR="$(cygpath -w "$OUT/data")" "$CTL" screen "$SID" --lines 14 2>&1; }
waitcheck() { if until_ok "$2"; then echo "PASS $1"; else echo "FAIL $1 (dot=$(dot))"; screen | sed "s/^/    | /"; FAILED=1; fi; }
send() { js "document.querySelector('.panel .xterm-helper-textarea').focus()" >/dev/null; ab keyboard type "$1" >/dev/null; ab press Enter >/dev/null; }

# 진짜 Codex가 아니라 가짜가 떠 있는지 먼저 본다(진짜면 모델을 호출해 토큰을 쓴다).
if ! until_ok "screen | grep -q 'OpenAI Codex (v0.172.0)'"; then echo '중단: 가짜 Codex가 아니에요'; screen | sed 's/^/    | /'; close_app; exit 1; fi
echo '== 입력만 기다리는 Codex는 표시가 없다(running)'
check '처음에는 작업 중이 아님' '[[ $(dot) != *working* ]]'

echo '== 지시를 보내면 파란 작업 중 → 끝나면 완료'
send "hello"
waitcheck 'Working 화면이면 파란 작업 중 점' '[[ $(dot) == "dot working rgb(110, 168, 255)" || $(dot) == "dot working rgb(37, 88, 200)" ]]'
waitcheck '끝나면 완료 점' '[[ $(dot) == "dot done"* ]]'

echo '== 승인 질문이면 승인 대기(승인 단추는 없음)'
sleep 5
send "NEEDAPPROVAL"
waitcheck '승인 질문이면 승인 대기 점' '[[ $(dot) == "dot waiting"* ]]'
check 'Lmux가 대신 답하는 승인 단추는 보이지 않음' '[[ $(approve_buttons) == 0 ]]'
ab press Enter >/dev/null
waitcheck '승인 뒤 다시 완료 점' '[[ $(dot) == "dot done"* || $(dot) == "dot working"* ]]'
waitcheck '끝나면 완료 점(2)' '[[ $(dot) == "dot done"* ]]'

close_app
echo "결과 폴더: $OUT"
if [ -z "$FAILED" ]; then echo '=== 모두 통과'; else echo '=== 실패 있음'; exit 1; fi
