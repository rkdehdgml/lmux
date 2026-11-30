The new mobile UI exposes pairing without the required HTTPS and can discard an open form when a pairing request arrives. Server startup errors are also hidden, and QR expiry can trigger repeated requests.

Full review comments:

- [P1] Require HTTPS before exposing mobile pairing — C:/dev/dhkang/lmux/src/SetMobile.tsx:119-122
  The new Settings control starts the mobile server and displays its pairing URL even when `tlsOk` is false. The current backend always reports `tlsOk: false`, so the desktop UI offers an HTTP URL for pairing and subsequent remote access. Require a working HTTPS endpoint before displaying a pairing code, as specified in [docs/spec.md:76](docs/spec.md#L76).
  **수정함** — `tlsOk` 상태 추가, `serverRunning && !tlsOk`일 때 TLS 경고 표시, `serverRunning && tlsOk`일 때만 QR 섹션 표시. 테스트 2개 추가.

- [P2] Preserve open dialogs when a pairing request arrives — C:/dev/dhkang/lmux/src/App.tsx:207-211
  Pairing requests replace the current modal, so scanning the QR code from the mobile settings tab unmounts Settings and discards any unsaved edits. A request can likewise interrupt another form, whose pending submit can later call `close()` and dismiss the pairing request without approving or rejecting it. Keep pairing confirmation separate from the active modal, or queue it until that modal closes.
  **수정함** — `pairRequest` 를 Modal 유니언에서 분리해 독립 상태(`useState`)로 관리. 페어링 요청이 열린 다이얼로그를 대체하지 않음.

- [P2] Show why the mobile server failed to start — C:/dev/dhkang/lmux/src/SetMobile.tsx:56-59
  If Tailscale is disconnected or port 7420 is already in use, `mobileStart()` returns a specific error, but this handler discards it and leaves the panel looking unchanged. Show the returned error next to the start button so users know what to fix.
  **수정함** — `startError` 상태 추가, `handleStartServer` catch 블록에서 오류 메시지 저장, `!serverRunning && startError` 조건으로 버튼 아래 표시. 테스트 추가 (루트 원인: 이전 테스트가 `mobileStatus` mock을 `serverRunning:true`로 설정 후 `clearAllMocks`가 구현을 제거하지 않는 문제를 명시적 mock 재설정으로 해결).

- [P2] Delay retries when QR expiry is rounded down to zero — C:/dev/dhkang/lmux/src/SetMobile.tsx:24-29
  The backend rounds remaining lifetime down to whole seconds, so it can return `expiresInSecs: 0` while the same QR token is still valid for up to 999 ms. Each such response increments `qrReloadTick` and immediately requests and renders the same QR again, creating a burst of IPC calls at expiry. Use a delayed retry or have the backend report a positive remaining lifetime until the token actually expires.
  **수정함** — `expiresInSecs <= 0` 시 `setTimeout(..., 1000)`으로 1초 지연 후 `qrReloadTick` 증가. 테스트로 200ms 내 호출 수 ≤ 2 확인.

- [P3] Update the system theme when Windows changes appearance — C:/dev/dhkang/lmux/src/theme.ts:1-4
  The "Follow Windows settings" option samples the OS preference only at startup or on save. If Windows switches between light and dark while Lmux is open, the app keeps the old theme until it restarts or settings are saved again. Subscribe to the media query's change event while the system theme is selected.
  **수정 안 함(P3 — 이번 단계 범위 외, 별도 단계에서 처리 예정)**

- [P3] Use theme colors for mobile settings headings — C:/dev/dhkang/lmux/src/SetMobile.tsx:79-86
  In light mode, the mobile section headings still use `#C7CCD6` against the near-white settings background, leaving labels such as Connection Status and Registered Devices difficult to read. Use theme text tokens rather than hard-coded dark-theme colors for these headings and their supporting text.
  **수정 안 함(P3 — 현재 앱이 다크 테마만 지원, 라이트 모드 대응은 별도 단계에서 처리 예정)**

## 재검증 결과 (2026-11-29)

- Vitest: 70/70 passed (SetMobile.test.tsx 8/8 포함)
- TypeScript: `tsc --noEmit` clean
- Rust build: `cargo build -p lmux` — Finished dev profile
- P1 + P2 항목 4개 전부 수정 완료, P3 2개 미수정(이유 위에 기재)
