# Stage 8 — 모바일 연동 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 이미 완성된 Rust 백엔드에 연결되는 모바일 설정 UI를 구현하고, 페어링 이벤트를 PC에 전달하는 Rust 한 줄을 추가한다.

**Architecture:** Rust axum 서버(port 7420, Tailscale IP만 바인딩)는 이미 완성. 프론트엔드에서 Tauri 커맨드(`mobile_*`)로 서버 제어·기기 관리를 한다. `handle_pair_begin`이 `app_handle.emit("mobile-pair-request", ...)`을 호출하도록 한 줄 수정하면 PC가 페어링 요청을 알 수 있다. 설정 패널에 "모바일 · 휴대폰" 탭을 추가하고, 상단바에 연결 상태 아이콘을 추가한다.

**Tech Stack:** React 19, TypeScript, Vitest, Tauri 2 (`@tauri-apps/api/core` invoke), Rust + axum

**Spec:** `docs/spec.md` §6-8, 목업 `docs/mockups/SetMobile.dc.html`

## Global Constraints

- 0.0.0.0 바인딩 금지 — Tailscale 100.x 바인딩만 허용 (Rust 이미 준수)
- 토큰 평문 저장 금지 — SHA-256 해시만 store에 저장 (Rust 이미 준수)
- 경로 탈출 차단 — `safe_resolve()` (Rust 이미 구현)
- 민감 파일(`.env`, `*.key` 등) 403 반환 (Rust 이미 구현)
- 색·간격·구성은 `docs/mockups/SetMobile.dc.html` 기준
- git 명령 금지 (사용자 지시 시만)
- 한국어 UI 텍스트

## Review Focus

1. 페어링 이벤트 emit 위치 — `handle_pair_begin` 수정 후 pair_id·code6·deviceName이 프론트에 올바르게 전달되는지 (Task 1)
2. QR 만료 타이머 — `expiresInSecs` 카운트다운이 0이 되면 `qr_info()` 재호출로 갱신되는지 (Task 3)
3. 서버 미실행 상태에서 UI 접근 — `mobile_status` 반환값이 `server_running: false`일 때 QR·기기 섹션이 숨겨지거나 비활성화되는지 (Task 3)
4. 권한 변경 즉시 반영 — `mobile_set_permission` 호출 후 기기 목록이 갱신되는지 (Task 3)
5. 접속 기록 길이 제한 — Rust `AccessLogger`는 최대 100건이지만 UI에서 무한 스크롤 없이 표시하는지 (Task 3)

---

### Task 1: Rust — 페어링 Tauri 이벤트 추가

**Files:**
- Modify: `src-tauri/src/mobile.rs:579-602` (handle_pair_begin)

**Interfaces:**
- Produces: Tauri event `"mobile-pair-request"` with payload `{ pairId: string, deviceName: string, code6: string }`

- [ ] **Step 1: 기존 mobile.rs 테스트를 실행해 현재 통과 여부 확인**

Run: `cd C:\dev\dhkang\lmux && cargo test -p lmux -- mobile --no-fail-fast 2>&1 | tail -20`
Expected: 모든 mobile 관련 테스트 PASS

- [ ] **Step 2: `handle_pair_begin`에 emit 추가**

`src-tauri/src/mobile.rs`의 `handle_pair_begin` 함수에서 `create_pair` 호출 뒤:

```rust
state.app_handle.emit("mobile-pair-request", serde_json::json!({
    "pairId": pair_id,
    "deviceName": device_name,
    "code6": code_6,
})).ok();
```

`tauri::Emitter` trait이 scope에 있는지 확인 — 없으면 `use tauri::Emitter;` 추가.

- [ ] **Step 3: Rust 빌드 통과 확인**

Run: `cd C:\dev\dhkang\lmux && cargo check -p lmux 2>&1 | tail -20`
Expected: `Finished` (warning 허용, error 없음)

- [ ] **Step 4: 테스트 재실행**

Run: `cd C:\dev\dhkang\lmux && cargo test -p lmux -- mobile 2>&1 | tail -20`
Expected: PASS (새 코드는 테스트 없는 hot path라 기존 테스트 그린이면 충분)

---

### Task 2: api.ts — 모바일 타입 + invoke 래퍼

**Files:**
- Modify: `src/api.ts`
- Test: `src/api.test.ts`

**Interfaces:**
- Consumes: Rust 타입 `store::MobileDevice`, `store::MobilePermission`, `mobile::MobileStatus`, `mobile::QrInfo`
- Produces:
  - `type MobilePermission = "view" | "input"`
  - `type MobileDevice = { id: string; name: string; tokenHash: string; permission: MobilePermission; registeredMs: number; lastSeenMs: number }`
  - `type MobileStatus = { serverRunning: boolean; ip: string | null; port: number; tlsOk: boolean; hostname: string | null }`
  - `type QrInfo = { url: string; svg: string; expiresInSecs: number }`
  - `api.mobileStart()`, `api.mobileStatus()`, `api.mobileQrInfo()`, `api.mobileApprovePairing(pairId)`, `api.mobileRejectPairing(pairId)`, `api.mobileRevokeDevice(deviceId)`, `api.mobileSetPermission(deviceId, permission)`, `api.mobileGetDevices()`, `api.mobileAccessLog()`

- [ ] **Step 1: api.test.ts에 타입 체크 테스트 작성**

```typescript
// src/api.test.ts 에 추가
import { type MobileDevice, type MobileStatus, type MobilePermission } from "./api";
test("MobilePermission values are view or input", () => {
  const p: MobilePermission = "view";
  expect(["view", "input"]).toContain(p);
});
test("MobileDevice has required fields", () => {
  const d: MobileDevice = {
    id: "x", name: "test", tokenHash: "hash",
    permission: "input", registeredMs: 0, lastSeenMs: 0,
  };
  expect(d.permission).toBe("input");
});
test("MobileStatus serverRunning defaults false shape", () => {
  const s: MobileStatus = {
    serverRunning: false, ip: null, port: 7420, tlsOk: false, hostname: null,
  };
  expect(s.port).toBe(7420);
});
```

- [ ] **Step 2: 테스트 실행 — 실패 확인**

Run: `cd C:\dev\dhkang\lmux && npx vitest run src/api.test.ts 2>&1 | tail -20`
Expected: FAIL (타입 없음)

- [ ] **Step 3: api.ts에 타입 + invoke 래퍼 추가**

`api.ts` 파일에 아래를 추가한다 (기존 export const api = { ... } 블록 위에 타입 추가, 블록 안에 메서드 추가):

타입:
```typescript
export type MobilePermission = "view" | "input";
export type MobileDevice = {
  id: string; name: string; tokenHash: string;
  permission: MobilePermission; registeredMs: number; lastSeenMs: number;
};
export type MobileStatus = {
  serverRunning: boolean; ip: string | null;
  port: number; tlsOk: boolean; hostname: string | null;
};
export type QrInfo = { url: string; svg: string; expiresInSecs: number };
```

api 객체에 추가:
```typescript
mobileStart: () => invoke<MobileStatus>("mobile_start"),
mobileStatus: () => invoke<MobileStatus>("mobile_status"),
mobileQrInfo: () => invoke<QrInfo>("mobile_qr_info"),
mobileApprovePairing: (pairId: string) => invoke<void>("mobile_approve_pairing", { pairId }),
mobileRejectPairing: (pairId: string) => invoke<void>("mobile_reject_pairing", { pairId }),
mobileRevokeDevice: (deviceId: string) => invoke<void>("mobile_revoke_device", { deviceId }),
mobileSetPermission: (deviceId: string, permission: MobilePermission) =>
  invoke<void>("mobile_set_permission", { deviceId, permission }),
mobileGetDevices: () => invoke<MobileDevice[]>("mobile_get_devices"),
mobileAccessLog: () => invoke<AccessEntry[]>("mobile_access_log"),
```

타입 추가:
```typescript
export type AccessEntry = {
  timestampMs: number; deviceName: string; action: string; target: string;
};
```

- [ ] **Step 4: 테스트 실행 — 통과 확인**

Run: `cd C:\dev\dhkang\lmux && npx vitest run src/api.test.ts 2>&1 | tail -20`
Expected: PASS

- [ ] **Step 5: TypeScript 타입 검사**

Run: `cd C:\dev\dhkang\lmux && npx tsc --noEmit 2>&1 | tail -20`
Expected: 오류 없음

---

### Task 3: SetMobile.tsx — 모바일 설정 UI

**Files:**
- Create: `src/SetMobile.tsx`
- Create: `src/SetMobile.test.tsx`

**Interfaces:**
- Consumes: `api.mobileStart`, `api.mobileStatus`, `api.mobileQrInfo`, `api.mobileGetDevices`, `api.mobileApprovePairing`, `api.mobileRejectPairing`, `api.mobileRevokeDevice`, `api.mobileSetPermission`, `api.mobileAccessLog`
- Consumes: `MobileDevice`, `MobileStatus`, `QrInfo`, `AccessEntry` from `./api`
- Produces: `export default function SetMobile(): JSX.Element`

**UI 섹션 (목업 기준):**
1. 연결 상태 카드: Tailscale 상태 배지, 모바일 서버 on/off, Tailscale 주소
2. QR 코드 카드: SVG QR + 남은 시간 카운트다운 + 주소 텍스트 (서버 실행 중일 때만)
3. 등록된 기기 카드: 기기 목록, 권한 토글(보기/입력), 해제 버튼
4. 접속 기록 카드: 최근 20건

- [ ] **Step 1: 실패 테스트 작성**

```typescript
// src/SetMobile.test.tsx
import { render, screen } from "@testing-library/react";
import { vi, test, expect, beforeEach } from "vitest";
import SetMobile from "./SetMobile";
import * as apiModule from "./api";

vi.mock("./api", () => ({
  api: {
    mobileStatus: vi.fn().mockResolvedValue({
      serverRunning: false, ip: null, port: 7420, tlsOk: false, hostname: null,
    }),
    mobileGetDevices: vi.fn().mockResolvedValue([]),
    mobileAccessLog: vi.fn().mockResolvedValue([]),
    mobileStart: vi.fn(),
    mobileQrInfo: vi.fn().mockResolvedValue({
      url: "http://test", svg: "<svg/>", expiresInSecs: 300,
    }),
  },
}));

beforeEach(() => { vi.clearAllMocks(); });

test("renders mobile settings heading", async () => {
  render(<SetMobile />);
  expect(await screen.findByText("모바일 · 휴대폰")).toBeInTheDocument();
});

test("shows server stopped badge when server not running", async () => {
  render(<SetMobile />);
  expect(await screen.findByText(/꺼짐|서버 꺼짐|미실행/)).toBeInTheDocument();
});

test("shows no devices message when device list empty", async () => {
  render(<SetMobile />);
  expect(await screen.findByText(/등록된 기기가 없어요|기기 없음/)).toBeInTheDocument();
});
```

- [ ] **Step 2: 테스트 실행 — 실패 확인**

Run: `cd C:\dev\dhkang\lmux && npx vitest run src/SetMobile.test.tsx 2>&1 | tail -20`
Expected: FAIL (컴포넌트 없음)

- [ ] **Step 3: SetMobile.tsx 구현**

`export default function SetMobile()` — 목업 기반으로 구현한다. 주요 사항:

- `useEffect`로 마운트 시 `api.mobileStatus()`, `api.mobileGetDevices()`, `api.mobileAccessLog()` 호출
- 서버 running 여부에 따라 "켜짐" / "꺼짐" 배지 표시
- "서버 켜기" 버튼 → `api.mobileStart()` 후 상태 갱신
- 서버 running 시 `api.mobileQrInfo()` 호출, `expiresInSecs` 카운트다운 (`useEffect` + `setInterval` 1초)
- 카운트다운 0이 되면 `api.mobileQrInfo()` 재호출 (QR 갱신)
- QR SVG는 `dangerouslySetInnerHTML={{ __html: qrInfo.svg }}` — Rust가 생성한 SVG, 사용자 입력 아님
- 기기별 "보기/입력" 토글 → `api.mobileSetPermission(device.id, perm)` 후 목록 재로드
- "해제" 버튼 → `api.mobileRevokeDevice(device.id)` 후 목록 재로드
- 접속 기록: 최근 20건 타임스탬프(날짜 + 시간) + 기기명 + 행동 + 대상

- [ ] **Step 4: 테스트 실행 — 통과 확인**

Run: `cd C:\dev\dhkang\lmux && npx vitest run src/SetMobile.test.tsx 2>&1 | tail -20`
Expected: PASS (3건)

- [ ] **Step 5: TypeScript 검사**

Run: `cd C:\dev\dhkang\lmux && npx tsc --noEmit 2>&1 | tail -20`
Expected: 오류 없음

---

### Task 4: SettingsPanel.tsx + icons.tsx — 모바일 탭 추가

**Files:**
- Modify: `src/SettingsPanel.tsx`
- Modify: `src/icons.tsx`
- Test: `src/SettingsPanel.test.tsx`

**Interfaces:**
- Consumes: `SetMobile` from `./SetMobile`
- Tab type: `"shells" | "notify" | "look" | "perf" | "keys" | "mobile" | "about"`
- 목록 순서: 셸 프로필 / 알림 / 화면 / 성능 / 단축키 / **모바일 · 휴대폰** / 정보 · 업데이트

- [ ] **Step 1: 실패 테스트 작성**

`src/SettingsPanel.test.tsx` (기존 파일에 추가):
```typescript
test("mobile nav item is present", async () => {
  render(<SettingsPanel onClose={() => {}} />);
  expect(await screen.findByRole("button", { name: /모바일/i })).toBeInTheDocument();
});
```

- [ ] **Step 2: 테스트 실행 — 실패 확인**

Run: `cd C:\dev\dhkang\lmux && npx vitest run src/SettingsPanel.test.tsx 2>&1 | tail -20`
Expected: FAIL

- [ ] **Step 3: icons.tsx에 PhoneIcon 추가**

```typescript
export function PhoneIcon() {
  return <Icon d="M17 2H7a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V4a2 2 0 0 0-2-2ZM12 18h.01" />;
}
```

- [ ] **Step 4: SettingsPanel.tsx 수정**

- `Tab` 타입에 `"mobile"` 추가
- `NAV_ITEMS` 배열에 `{ id: "mobile", label: "모바일 · 휴대폰" }` 추가 (단축키 뒤, 정보 앞)
- `import SetMobile from "./SetMobile"` 추가
- `{activeTab === "mobile" && <SetMobile />}` 추가

- [ ] **Step 5: 테스트 실행 — 통과 확인**

Run: `cd C:\dev\dhkang\lmux && npx vitest run src/SettingsPanel.test.tsx 2>&1 | tail -20`
Expected: PASS

- [ ] **Step 6: TypeScript 검사**

Run: `cd C:\dev\dhkang\lmux && npx tsc --noEmit 2>&1 | tail -20`
Expected: 오류 없음

---

### Task 5: App.tsx — 상단바 아이콘 + 페어링 승인 모달

**Files:**
- Modify: `src/App.tsx`

**Interfaces:**
- Consumes: `listen` from `@tauri-apps/api/event`
- Consumes: `api.mobileStatus`, `api.mobileApprovePairing`, `api.mobileRejectPairing`, `PhoneIcon` from `./icons`
- Tauri event `"mobile-pair-request"` payload: `{ pairId: string; deviceName: string; code6: string }`
- Modal type: 기존 `Modal` union에 `{ type: "pair-request"; pairId: string; deviceName: string; code6: string }` 추가

**상단바 아이콘 위치:** 기어 아이콘 왼쪽 (기존 알림 아이콘이 있다면 그 옆)

- [ ] **Step 1: App.tsx에 mobile-pair-request 이벤트 리스너 추가**

`useEffect`에서 `listen("mobile-pair-request", (ev) => { ... })` 호출.
페이로드 타입: `{ pairId: string; deviceName: string; code6: string }`.
수신 시 `setModal({ type: "pair-request", ...ev.payload })`.
cleanup에서 `unlisten()` 호출.

- [ ] **Step 2: Modal 타입에 pair-request 추가**

```typescript
| { type: "pair-request"; pairId: string; deviceName: string; code6: string }
```

- [ ] **Step 3: 상단바에 PhoneIcon 버튼 추가**

`mobileStatus` 상태를 `useState<boolean>(false)`로 관리.
마운트 시 `api.mobileStatus().then(s => setMobileActive(s.serverRunning))`.
상단바 `<button className="btn ghost icon-btn">` + `<PhoneIcon />` 추가.
`mobileActive`가 `true`일 때 버튼에 초록 점(연결 표시) 추가 — CSS `.phone-btn.active::after`.
클릭 시 `setModal({ type: "settings" })` → 설정 패널 모바일 탭으로 이동 대신,
직접 `setModal({ type: "settings" })` 호출 (설정 열기). **단순하게 설정 패널 열기.**

- [ ] **Step 4: 페어링 승인 모달 렌더링**

기존 Dialog 패턴과 동일하게:
```tsx
{modal?.type === "pair-request" && (
  <Dialog
    title="새 기기 연결 요청"
    description={`"${modal.deviceName}" 기기가 연결을 요청했어요.\n아래 6자리 코드가 휴대폰 화면과 같은지 확인하세요.`}
    submit="승인"
    cancel="거부"
    onClose={close}
    onSubmit={async () => {
      await api.mobileApprovePairing(modal.pairId);
      close();
    }}
    onCancel={async () => {
      await api.mobileRejectPairing(modal.pairId);
      close();
    }}
  >
    <div style={{ fontSize: 36, letterSpacing: "0.3em", fontWeight: 700, color: "var(--accent)", textAlign: "center", padding: "16px 0" }}>
      {modal.code6}
    </div>
  </Dialog>
)}
```

Dialog 컴포넌트가 `children`을 지원하는지 확인. 지원 안 하면 `description`에 코드 포함.

- [ ] **Step 5: TypeScript 검사**

Run: `cd C:\dev\dhkang\lmux && npx tsc --noEmit 2>&1 | tail -20`
Expected: 오류 없음

---

### Task 6: 전체 빌드 + 단위 테스트 통과

**Files:**
- 없음 (검증 전용)

- [ ] **Step 1: 전체 단위 테스트 실행**

Run: `cd C:\dev\dhkang\lmux && npx vitest run 2>&1 | tail -30`
Expected: 모든 테스트 PASS, 실패 0건

- [ ] **Step 2: Rust 빌드 (전체)**

Run: `cd C:\dev\dhkang\lmux && cargo build -p lmux 2>&1 | tail -20`
Expected: `Finished` (warning 허용, error 없음)

- [ ] **Step 3: Rust 테스트 전체 실행**

Run: `cd C:\dev\dhkang\lmux && cargo test -p lmux 2>&1 | tail -20`
Expected: 모든 테스트 PASS

- [ ] **Step 4: Tauri 개발 빌드 확인**

Run: `cd C:\dev\dhkang\lmux && npx tsc --noEmit 2>&1 | tail -10`
Expected: 오류 없음

---

## 자기 검토 (Self-Review)

**1. Spec 커버리지:**
- Tailscale IP만 바인딩 → Rust 이미 구현 ✓
- tailscale cert HTTPS → `tls_ok` 필드 UI에 표시 ✓ (현재는 항상 false, 추후 확장)
- QR 1회용 + 6자리 코드 → Task 1 + Task 3 ✓
- 기기별 토큰·권한·해제 → Task 3 ✓
- PWA 세션 목록·터미널·파일 보기 → Rust + mobile_pwa.rs 이미 구현 ✓
- 새 셸 열기 금지 → `handle_terminal_input`이 `check_input_permission`만 허용, `session_create` 없음 ✓
- 접속 기록 → Task 3 UI ✓
- Web Push 알림 → `handle_push_subscribe` 이미 구현, UI에서 "알림 허용" 버튼 추가 가능 (현재는 PWA가 직접 구독)
- 폰 연결 표시 → Task 5 상단바 아이콘 ✓

**2. 누락 없음.** 각 Task가 독립적으로 테스트 가능.

**3. 타입 일관성:**
- `MobilePermission`: Task 2에서 `"view" | "input"`, Task 3·4·5 모두 동일 타입 사용.
- `MobileDevice.id`: `api.mobileRevokeDevice(deviceId)`, `api.mobileSetPermission(deviceId, ...)` 모두 `device.id` 사용.

**4. Review Focus 테스트 연결:**
- 페어링 이벤트 emit → Task 1 Step 4 (cargo test)
- QR 갱신 → Task 3 테스트에 타이머 모킹 추가 가능 (현재는 기본 렌더 테스트)
- 서버 미실행 UI → Task 3 테스트에 `server_running: false` 케이스 커버 ✓
- 권한 변경 → Task 3 (통합 테스트 수준; 단위 테스트는 render 확인)
- 접속 기록 → Task 3 (목록 렌더 확인)

**5. 비율:** 계획이 코드보다 길지 않음. 각 단계 명확.
