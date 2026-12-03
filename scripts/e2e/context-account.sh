#!/usr/bin/env bash
# 손으로 입력한 claude의 컨텍스트·상태·구독 한도와 계정 전환 확인. 가짜 claude·가짜 로그인 사용. Git Bash에서 실행.
# 필요: agent-browser, node, 테스트 전용 앱 ID 빌드(E2E_TARGET). 사용자의 Lmux·계정은 건드리지 않는다.
cd "$(dirname "$0")"
ROOT="$(cd ../.. && pwd)"
export OUT="${OUT:-${TMPDIR:-/tmp}/lmux-e2e}/context-account"
rm -rf "$OUT"; mkdir -p "$OUT/data" "$OUT/pa"
[[ -n $E2E_TARGET ]] || { echo "E2E_TARGET이 필요해요(테스트 전용 앱 ID 빌드 폴더)" >&2; exit 2; }
EXE="$E2E_TARGET/release/Lmux.exe"
[[ -f $EXE ]] || { echo "실행 파일이 없어요: $EXE" >&2; exit 2; }
[[ $(cygpath -w "$EXE") == *"\AppData\Local\Lmux\\"* ]] && { echo "설치된 Lmux는 쓰지 않아요" >&2; exit 2; }
CLEAN=$(env | grep -oE '^(CLAUDE[A-Z_]*|AI_AGENT|CODEX_COMPANION[A-Z_]*|LMUX_SESSION_ID|LMUX_CLI)' | sed 's/^/-u /' | tr '
' ' ')
S=lmux-e2e-ctxacc
PORT=9341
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
  env $CLEAN USERPROFILE="$(cygpath -w "$OUT/home")" HOME="$(cygpath -w "$OUT/home")" LMUX_DATA_DIR="$(cygpath -w "$OUT/data")" \
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=$PORT" "$EXE" >>"$OUT/app.log" 2>&1 &
  sleep 6
  ab --cdp $PORT snapshot -i >/dev/null
  js "window.__TAURI_INTERNALS__.invoke('get_settings').then(s=>window.__TAURI_INTERNALS__.invoke('save_settings',{settings:{...s,minimizeToTray:false,restoreSessions:false}}))" >/dev/null; sleep 1
}
new_session() { # 이름, 셸 이름 앞부분
  button "pa 새 세션"; sleep 1
  ab fill '#ns-name' "$1" >/dev/null
  js "[...document.querySelectorAll('.segment')].find(l => l.textContent.trim().toLowerCase().startsWith('$2')).querySelector('input').click()" >/dev/null
  ab select '#ns-agent' none >/dev/null
  button '세션 열기'; sleep 5
}
sid() { saved "s.sessions.find(x=>x.name==='$1').id"; }
login() { printf '{"oauthAccount":{"emailAddress":"%s"}}' "$1" > "$OUT/home/.claude.json"; }
header() { js "(document.querySelector('.usage-cluster')?.innerText??'없음').replace(/\n+/g,' ')" | tr -d '"'; }
ctx() { js "[...document.querySelectorAll('.ctx-ring-num')].map(e=>e.innerText).join(',')" | tr -d '"'; }
until_ok() { local i; for i in $(seq 20); do eval "$1" && return 0; sleep 1; done; return 1; }
waitcheck() { if until_ok "$2"; then echo "PASS $1"; else echo "FAIL $1 (header=$(header) ctx=$(ctx))"; FAILED=1; fi; }

mkdir -p "$OUT/bin" "$OUT/home/.claude" "$OUT/home/AppData/Local" "$OUT/home/AppData/Roaming"  # AppData가 없으면 WebView2가 안 뜬다
printf '@echo off\r\nnode "%s" %%*\r\n' "$(cygpath -w "$PWD/fake-claude.cjs")" > "$OUT/bin/claude.cmd"
printf '#!/bin/sh\nexec node "%s" "$@"\n' "$(cygpath -m "$PWD/fake-claude.cjs")" > "$OUT/bin/claude"
printf 'export PATH="%s:$PATH"\n' "$(cygpath -u "$OUT/bin")" > "$OUT/home/.bash_profile"
export PATH="$OUT/bin:$PATH"
# 에이전트 없는 세션은 lmuxctl이 다루지 않으므로 보이는 패널(1개)의 터미널에 직접 입력한다.
send() { js "document.querySelector('.panel .xterm-helper-textarea').focus()" >/dev/null; ab keyboard type "$2" >/dev/null; ab press Enter >/dev/null; sleep 3; }
login a@x.com
launch
button '프로젝트 추가'; sleep 1
ab fill '#np-path' "$(cygpath -w "$OUT/pa")" >/dev/null; sleep 1
button '추가하고 세션 열기'; sleep 1; button '닫기'; sleep 1

echo '== PowerShell에서 손으로 claude 입력'
new_session ps ''
# 앱이 PATH를 다시 만들 수 있어 세션 안에서 가짜 claude를 앞에 둔다(래퍼 함수는 부를 때 찾는다).
send ps "\$env:PATH='$(cygpath -w "$OUT/bin");'+\$env:PATH"
send ps '(Get-Command claude -CommandType Application)[0].Source | Set-Content which.txt'
if ! grep -qF 'context-account\bin\claude' "$OUT/pa/which.txt"; then echo "중단: 가짜 claude가 먼저 잡히지 않아요: $(cat "$OUT/pa/which.txt")"; close_app; exit 1; fi

send ps 'claude 23'
waitcheck '손으로 입력한 claude → 5시간 한도 23%' '[[ $(header) == *"23%"* ]]'
waitcheck '컨텍스트 표시 23K/1000K' '[[ $(ctx) == *"23K/1000K"* ]]'
shot 01-manual
# 사이드바 점: 작업 중이면 파란색(--working). 훅이 없으면 running(글자색)에 머문다.
dotinfo() { js "(()=>{const d=[...document.querySelectorAll('.sess-wrap')].find(r=>r.querySelector('.sess-name')?.textContent==='ps')?.querySelector('.dot');return d?d.className+' '+getComputedStyle(d).backgroundColor:'none'})()" | tr -d '"'; }
send ps 'w'
waitcheck '작업 중 → 파란 점' '[[ $(dotinfo) == "dot working rgb(110, 168, 255)" || $(dotinfo) == "dot working rgb(37, 88, 200)" ]]'
send ps 's'
waitcheck '응답 끝 → 완료 점' '[[ $(dotinfo) == "dot done"* ]]'

echo '== 계정 전환: 전환 전에 켠 claude의 값은 새 계정에 안 보임'
login b@x.com
send ps '77'
waitcheck '이전 계정 한도가 사라짐(77%도 23%도 없음)' '[[ $(header) != *"%"* ]]'
waitcheck '컨텍스트는 계속 갱신 77K' '[[ $(ctx) == *"77K/1000K"* ]]'
shot 02-switched

echo '== Lmux 세션을 닫지 않고 claude만 다시 입력'
send ps 'q'
send ps 'claude 41'
waitcheck '새 계정 한도 41%' '[[ $(header) == *"41%"* ]]'
send ps 'q'
shot 03-restarted

echo '== Git Bash·cmd에서 손으로 입력'
new_session gb 'git'
send gb 'type -P claude > which-gb.txt'
if ! grep -q context-account/bin/claude "$OUT/pa/which-gb.txt"; then echo "중단: Git Bash에서 가짜 claude가 먼저가 아니에요: $(cat "$OUT/pa/which-gb.txt")"; close_app; exit 1; fi
send gb 'claude 52'
waitcheck 'Git Bash 52%' '[[ $(header) == *"52%"* ]]'
send gb 'q'
new_session cm cmd
send cm "set PATH=$(cygpath -w "$OUT/bin");%PATH%"
send cm 'where claude > which-cm.txt'
if ! head -1 "$OUT/pa/which-cm.txt" | grep -qF 'context-account\bin\claude'; then echo '중단: cmd에서 가짜 claude가 먼저가 아니에요'; close_app; exit 1; fi
send cm 'claude 64'
waitcheck 'cmd 64%' '[[ $(header) == *"64%"* ]]'
send cm 'q'
shot 04-shells

if wsl.exe -d Ubuntu -- sh -c 'command -v tmux && command -v socat' >/dev/null 2>&1; then
  echo '== WSL 세션: claude 래퍼와 설정 파일이 pane에 들어가는지(claude는 실행하지 않는다)'
  new_session ws 'wsl'; sleep 4
  send ws '{ type -t claude; test -f "$LMUX_CLAUDE_SETTINGS" && echo SETTINGS; } > which-wsl.txt'
  waitcheck 'WSL: claude 함수 + 설정 파일 경로' '[[ $(tr "\n" " " < "$OUT/pa/which-wsl.txt") == "function SETTINGS " ]]'
  js "document.querySelector('.panel .ph [aria-label=\"세션 삭제\"]')?.click()" >/dev/null; sleep 1; button '삭제'; sleep 3
fi

check '화면 오류 없음' '[[ -z $(ab errors) ]]'
close_app
ab close >/dev/null
echo "screenshots: $OUT"
if [ -z "$FAILED" ]; then echo '=== 모두 통과'; else echo '=== 실패 있음'; exit 1; fi