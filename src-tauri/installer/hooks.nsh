; Lmux 설치기 훅: 설치가 끝나면 lmux-cli 스킬(파일 1개)을 Windows·WSL에 설치할지 위치별로 묻는다.
; - 조용한 설치(/S)에서는 묻지 않는다.
; - 이미 같은 내용이면 묻지 않고, 다른 내용이 있으면 덮어쓸지 먼저 묻는다(기존 파일은 SKILL.md.bak으로 남긴다).
; - 앱 안의 "설정 > 스킬"과 같은 규칙이다. 여기서 한 번 물었으면 앱 첫 실행 때 다시 묻지 않는다.
; - WSL은 기본 배포판의 홈(~/.claude)만 다룬다. 다른 배포판은 앱 설정에서 설치한다.

!macro NSIS_HOOK_POSTINSTALL
  ${IfNot} ${Silent}
    Push $R0
    Push $R1
    Push $0

    ; 설치용 원본($INSTDIR\skill\SKILL.md)은 tauri.conf.json의 resources로 이미 설치돼 있다.

    ; ── Windows ──
    StrCpy $R0 "$PROFILE\.claude\skills\lmux-cli"
    IfFileExists "$R0\SKILL.md" lmux_win_exists lmux_win_ask

    lmux_win_exists:
      nsExec::Exec `cmd.exe /c fc /b "$R0\SKILL.md" "$INSTDIR\skill\SKILL.md" >nul 2>&1`
      Pop $0
      StrCmp $0 "0" lmux_win_done
      MessageBox MB_YESNO|MB_ICONEXCLAMATION "Windows에 이미 lmux-cli 스킬이 있는데 내용이 달라요.$\n$\n덮어쓸까요? (기존 파일은 SKILL.md.bak으로 남겨 둬요)" IDNO lmux_win_done
      CopyFiles /SILENT "$R0\SKILL.md" "$R0\SKILL.md.bak"
      Goto lmux_win_copy

    lmux_win_ask:
      MessageBox MB_YESNO|MB_ICONQUESTION "lmux-cli 스킬을 설치할까요? (Windows)$\n$\nClaude가 Lmux 안의 Codex 같은 다른 에이전트에게 일을 맡길 수 있게 해 주는 스킬이에요.$\n파일 하나($R0\SKILL.md)만 설치되고, 나중에 앱의 설정 > 스킬에서 지울 수 있어요." IDNO lmux_win_done

    lmux_win_copy:
      CreateDirectory "$R0"
      ClearErrors
      CopyFiles /SILENT "$INSTDIR\skill\SKILL.md" "$R0\SKILL.md"
      IfErrors 0 lmux_win_done
      MessageBox MB_OK|MB_ICONEXCLAMATION "Windows에 스킬을 설치하지 못했어요. 앱의 설정 > 스킬에서 다시 시도해 주세요."

    lmux_win_done:

    ; ── WSL(기본 배포판) ──
    IfFileExists "$SYSDIR\wsl.exe" 0 lmux_wsl_done
    ; 종료 코드: 10 없음, 11 같음, 12 다름. 그 밖(WSL을 쓸 수 없음 등)이면 건너뛴다.
    nsExec::Exec `"$SYSDIR\wsl.exe" -e sh -c "f=$$HOME/.claude/skills/lmux-cli/SKILL.md; [ -f $$f ] || exit 10; s=$$(wslpath -u '$INSTDIR\skill\SKILL.md'); cmp -s $$f $$s && exit 11; exit 12"`
    Pop $0
    StrCmp $0 "11" lmux_wsl_done
    StrCmp $0 "10" lmux_wsl_ask
    StrCmp $0 "12" lmux_wsl_diff lmux_wsl_done

    lmux_wsl_diff:
      MessageBox MB_YESNO|MB_ICONEXCLAMATION "WSL에 이미 lmux-cli 스킬이 있는데 내용이 달라요.$\n$\n덮어쓸까요? (기존 파일은 SKILL.md.bak으로 남겨 둬요)" IDNO lmux_wsl_done
      Goto lmux_wsl_copy

    lmux_wsl_ask:
      MessageBox MB_YESNO|MB_ICONQUESTION "lmux-cli 스킬을 설치할까요? (WSL)$\n$\nWSL 안의 Claude에서도 Lmux 안의 다른 에이전트에게 일을 맡길 수 있게 해 주는 스킬이에요.$\n파일 하나(~/.claude/skills/lmux-cli/SKILL.md)만 설치돼요." IDNO lmux_wsl_done

    lmux_wsl_copy:
      nsExec::Exec `"$SYSDIR\wsl.exe" -e sh -c "d=$$HOME/.claude/skills/lmux-cli; mkdir -p $$d && { [ ! -f $$d/SKILL.md ] || cp $$d/SKILL.md $$d/SKILL.md.bak; } && cp $$(wslpath -u '$INSTDIR\skill\SKILL.md') $$d/SKILL.md"`
      Pop $0
      StrCmp $0 "0" lmux_wsl_done
      MessageBox MB_OK|MB_ICONEXCLAMATION "WSL에 스킬을 설치하지 못했어요. 앱의 설정 > 스킬에서 다시 시도해 주세요."

    lmux_wsl_done:

    ; 여기서 물었으니 앱 첫 실행 때는 다시 묻지 않는다.
    CreateDirectory "$APPDATA\io.github.lmux.app"
    FileOpen $0 "$APPDATA\io.github.lmux.app\skill-prompt-done" w
    FileWrite $0 "done"
    FileClose $0

    Pop $0
    Pop $R1
    Pop $R0
  ${EndIf}
!macroend
