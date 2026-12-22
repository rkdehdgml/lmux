# r48 검토
파일 수정 금지, git 금지. 대상은 `src/TerminalView.tsx`의 start() 앞부분과 `src/TerminalView.test.tsx` 마지막 시험뿐이다.
- 문제: 글꼴 응답이 오지 않으면 `await loadFont`가 끝나지 않아 term.open이 불리지 않고 빈 화면이 됐다.
- 수정: 최대 1초만 기다린 뒤 열고, 글꼴이 늦게 오면 fontFamily를 바꿨다 되돌려 다시 재고 clearTextureAtlas 뒤 scheduleFit.
볼 것: 해제 뒤 접근, 설정 변경(stopPrefs 구독)과의 순서, 크기 알림 유실, WebGL을 끈 경우.
결과: 심각도·파일:줄·재현. 10줄 이내. 없으면 "높음 0, 중간 0".
