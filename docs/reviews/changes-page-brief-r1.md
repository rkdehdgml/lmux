# 변경 사항 페이지·좌우 비교 검토 1차
저장소 /mnt/d/dev/lmux. 파일 수정 금지, git은 읽기(diff·status·log)만, 빌드·시험 실행 금지, 외부 전송 금지.
요구: 변경 사항을 모달이 아닌 페이지로 연다. 소스 파일을 누르면 왼쪽 기존·오른쪽 바뀐 내용을 줄 맞춰 비교한다. 한글·엑셀 같은 문서는 비교하지 않는다.
대상(커밋 안 된 변경 전체): src-tauri/src/file_diff.rs(새), changes.rs의 svn_diff_file·git_diff_file·parse_svn_status, src/sideBySide.ts·DiffView.tsx·changes.css(새), ChangesPanel.tsx, App.tsx(changesId·setSpace·goChat·pressMenu·openChanges), TopActions.tsx, keys.ts.
볼 것: 화면 이동·닫기 상태 오류, 다른 폴더·프로젝트에 커밋될 위험, 커밋 메시지 유실, 늦은 응답, 인코딩·줄 끝·큰 파일·이름에 @가 든 파일, 좌우 줄 어긋남, 단축키 충돌, 접근성.
결과: 심각도(높음/중간/낮음)·파일:줄·재현 방법. 15줄 이내. 마지막 줄 "높음 N, 중간 N, 낮음 N".
