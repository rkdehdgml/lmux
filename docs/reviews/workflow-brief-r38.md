# 교차검증 38차 (읽기 전용)
**어떤 파일도 수정하지 마라**. 한국어. 작업 폴더 `/mnt/d/dev/lmux`. 표 없이 10줄 이내.
37차 중간 2건 수정 확인:
1. `src/groups.ts` `runMembers`: 8개를 넘으면 워크플로와 무관한 세션부터 뺀다(시험 `src/groups.test.ts` 마지막).
2. `src/App.tsx` `onKey`: 없는 패널 번호의 Ctrl+N·Ctrl+Shift+N은 `preventDefault` 전에 돌려보내 터미널로 간다.
답: 해결 여부, 새 높음·중간만(파일:줄, 재현, 권장 수정). 마지막 줄 "높음 N개·중간 N개".
