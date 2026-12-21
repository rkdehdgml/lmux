# 읽기 전용 검증: 계정 전환 수정 2건
파일 수정·생성 금지, git add/commit/push 등 저장소를 바꾸는 명령 금지(git diff 읽기는 가능), 빌드 금지, 토큰·로그인 파일 내용 출력 금지.
배경: docs/reviews/account-switch-ui.md 의 A(안내가 계정 창 뒤에 가림)와 D("기본 계정" 선택이 저장 안 됨)만 고쳤다. 나머지 항목은 이번 범위가 아니다.
대상: `git diff -- src/App.tsx src/styles.css src-tauri/src/lib.rs` (account_change, session_set_account, noticeBanner).
확인: 두 버그가 실제로 해소됐는지, 고친 코드가 새 결함(불필요한 세션 종료, 대화 승계 실패, AccountRestart·EditSession에서 값이 그대로인데 지정이 풀림, 안내 중복·누락, 다른 모달 영향)을 만들었는지.
결과 형식: 항목별 판정 + 파일:줄 근거 + 심각도(높음/중간/낮음). 마지막 줄에 "검토 끝".
