# 메모리·속도 조사 (2026-12-24, 노트북에서 이어서)

## 결론
**램을 많이 쓰는 것은 Lmux 자체가 아니라, WSL 안의 Claude 세션마다 따로 뜨는 브라우저용 MCP 서버다.** 디스크와 CPU는 Lmux의 사용량 집계가 원인이었고 고쳤다(D168).

## 잰 값 (32GB PC, WSL Claude 4개·Codex 2개 실행 중)
| 대상 | 메모리 | 비고 |
|---|---|---|
| WSL 전체(`vmmemWSL`) | 약 4,800MB | 아래 WSL 항목을 모두 담고 있다 |
| ├ chrome-devtools MCP (34개 프로세스) | 약 2,400MB | 세션마다 두 벌(플러그인 + `chrome-win`) |
| ├ claude 4개 | 약 900MB | |
| ├ playwright MCP (12개) | 약 790MB | 세션마다 한 벌 |
| └ codex 4개 | 약 580MB | |
| Lmux.exe | 약 18MB | |
| Lmux의 WebView2 | 약 317MB | GPU 146, 화면 113 |

WSL 안의 값은 RSS라 여러 프로세스가 함께 쓰는 부분이 겹쳐 세어진다. 실제로 줄어드는 양은 이보다 작을 수 있다. 잴 때 PC의 남은 메모리는 약 17.9GB였으므로, 느려지는 순간의 원인이 메모리 부족인지는 아직 확인하지 못했다.

## 한 일
- 사용량 집계가 기록을 매번 처음부터 읽던 것을 고쳤다(D168). 고치기 전 1분에 1.73GB 읽기, CPU 8.8초. 고친 시험용 앱은 35초에 2.3MB 읽기, CPU 0.25초(세션이 없는 새 데이터 폴더에서 잰 값이라 조건이 같지는 않다). 설치한 뒤 평소 환경에서 다시 잰다.

## 남은 일 (효과가 큰 순서)
1. **[사용자 결정] 브라우저 MCP 줄이기.** `~/.claude/settings.json`의 플러그인 `chrome-devtools-mcp`·`playwright`와 `~/.claude.json`의 `chrome-win`이 새 세션마다 뜬다. 기본 브라우저가 `ego-browser`이므로 플러그인 둘을 끄면 세션마다 약 500MB(RSS 기준)가 줄 것으로 본다. 잃는 것: 두 도구를 대체 수단으로 쓸 수 없다. 이미 떠 있는 세션은 다시 시작해야 준다. 사용자 설정이라 묻지 않고 바꾸지 않았다. 노트북의 설정은 따로 확인한다.
2. **[사용자 결정] 앱을 켤 때 모든 세션을 되살리지 않기.** 지금은 마지막에 돌던 세션을 전부 시작한다(`store.rs`의 `restore_sessions`, `App.tsx`). 화면에 보이는 것만 시작하고 나머지는 누를 때 시작하면 세션 수만큼 준다. 잃는 것: 숨긴 세션의 자동 재개.
3. Codex 화면 감시(`lib.rs`의 `watch_codex_state`). 출력이 이어지면 세션마다 매초 최대 8MB를 복사해 다시 해석한다. 조용할 때도 5초마다 읽는다. 5초를 30초로, 출력 중에는 2~3초로 늘린다. 비용은 추정이라 먼저 잰다.
4. 최소화·트레이일 때 WebView2의 메모리 목표를 Low로 낮추기(`SetMemoryUsageTargetLevel`). 효과는 재지 않았다.
5. 세션 출력 버퍼(세션마다 최대 8MB, `ring.rs`)와 xterm 되감기 줄 수. 코드로 계산한 값이며 실제로는 크지 않다.

## 다시 재는 법
- Windows: 작업 관리자에서 `Lmux.exe`(하위 WebView2 포함)와 `vmmemWSL`.
- WSL: `ps -eo rss,args --sort=-rss | head -40`
- Lmux의 읽기량: PowerShell에서 `(Get-CimInstance Win32_Process -Filter "Name='Lmux.exe'").ReadTransferCount`를 1분 간격으로 두 번 재서 뺀다.
