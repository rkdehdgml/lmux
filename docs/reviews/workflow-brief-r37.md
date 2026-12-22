# 교차검증 37차 (읽기 전용)
**어떤 파일도 수정하지 마라**. 한국어. 작업 폴더 `/mnt/d/dev/lmux`. 표 없이 12줄 이내.
36차 수정 확인:
1. 높음(설정에서 워크플로를 끄면 미저장 노트 유실): `src/HomeView.tsx` `menus = workflowEnabled || obDirty`. 시험 `src/HomeViewDirty.test.tsx`.
2. 중간(패널 단축키 4번까지): `src/keys.ts` 1~8.
3. 중간(기존 5~8단계 실행 기록): `src/groups.ts` `runMembers`, `src/App.tsx` HomeView `onOpenTerminal`.
이 수정이 새로 만든 문제도 찾는다(HomeView 숨김 상태의 부작용, Ctrl+5~8을 셸에서 가로채는 영향 포함).
답: 1~3 해결 여부 한 줄씩, 새 높음·중간만(파일:줄, 재현, 권장 수정). 마지막 줄 "높음 N개·중간 N개".
