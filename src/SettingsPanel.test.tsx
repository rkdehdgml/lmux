// @vitest-environment jsdom
import { vi, test, expect, beforeEach, afterEach } from "vitest";
import { render, screen, cleanup, fireEvent, waitFor } from "@testing-library/react";
import SettingsPanel from "./SettingsPanel";
import { DEFAULT_SETTINGS } from "./api";

const mockSettings = { ...DEFAULT_SETTINGS };

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn().mockImplementation((cmd: string) => {
    if (cmd === "get_settings") return Promise.resolve(mockSettings);
    if (cmd === "save_settings") return Promise.resolve();
    return Promise.resolve();
  }),
}));

beforeEach(() => {
  vi.clearAllMocks();
  Object.defineProperty(window, "matchMedia", {
    writable: true,
    value: vi.fn().mockReturnValue({
      matches: false,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }),
  });
});

afterEach(() => {
  cleanup();
});

test("renders settings nav items", async () => {
  render(<SettingsPanel onClose={() => {}} />);
  expect(screen.getByRole("button", { name: "셸 프로필" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "알림" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "정보 · 업데이트" })).toBeTruthy();
});

test("renders initial screen heading", async () => {
  render(<SettingsPanel onClose={() => {}} />);
  expect(screen.getByRole("heading", { name: "셸 프로필" })).toBeTruthy();
});

test("mobile nav item is present", async () => {
  render(<SettingsPanel onClose={() => {}} />);
  expect(await screen.findByRole("button", { name: /모바일/i })).toBeTruthy();
});

test("renders mobile tab content when initialTab is mobile", async () => {
  render(<SettingsPanel onClose={() => {}} initialTab="mobile" />);
  expect(await screen.findByRole("heading", { level: 2, name: /모바일/ })).toBeTruthy();
});

test("save button shows saved-ok feedback after successful save", async () => {
  render(<SettingsPanel onClose={() => {}} />);

  const saveBtn = screen.getByRole("button", { name: "저장" });
  await waitFor(() => expect((saveBtn as HTMLButtonElement).disabled).toBe(false)); // 설정을 읽어 온 뒤
  fireEvent.click(saveBtn);

  await waitFor(() => {
    expect(screen.getByRole("button", { name: "저장됨 ✓" })).toBeTruthy();
  });
  await waitFor(() => {
    expect(screen.getByRole("button", { name: "저장됨 ✓" }).className).toContain("saved-ok");
  });
});

test("저장에 실패하면 이유를 알린다", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  vi.mocked(invoke).mockImplementation((cmd: string) =>
    cmd === "save_settings"
      ? Promise.reject("저장하지 못했어요: 디스크 오류")
      : Promise.resolve(mockSettings),
  );
  render(<SettingsPanel onClose={() => {}} />);
  const save = screen.getByRole("button", { name: "저장" }) as HTMLButtonElement;
  await waitFor(() => expect(save.disabled).toBe(false));
  fireEvent.click(save);
  await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("디스크 오류"));
});

test("저장한 설정을 읽어 오기 전에는 저장할 수 없다(기본값이 덮어쓰지 않게)", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  let arrive!: (s: typeof mockSettings) => void;
  vi.mocked(invoke).mockImplementation((cmd: string) =>
    cmd === "get_settings" ? new Promise((resolve) => (arrive = resolve)) : Promise.resolve(),
  );
  render(<SettingsPanel onClose={() => {}} />);
  const save = screen.getByRole("button", { name: "저장" }) as HTMLButtonElement;
  expect(save.disabled).toBe(true);
  arrive(mockSettings);
  await waitFor(() => expect(save.disabled).toBe(false));
});

test("설정을 읽지 못하면 이유를 알리고 저장하지 못하게 한다", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  vi.mocked(invoke).mockImplementation((cmd: string) =>
    cmd === "get_settings" ? Promise.reject("파일이 깨졌어요") : Promise.resolve(),
  );
  render(<SettingsPanel onClose={() => {}} />);
  await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("파일이 깨졌어요"));
  expect((screen.getByRole("button", { name: "저장" }) as HTMLButtonElement).disabled).toBe(true);
});

test("읽어 오는 동안 고친 글꼴과 읽어 온 나머지 설정이 함께 저장된다", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  let arrive!: (s: typeof mockSettings) => void;
  const saved: unknown[] = [];
  vi.mocked(invoke).mockImplementation((cmd: string, args?: unknown) => {
    if (cmd === "get_settings") return new Promise((resolve) => (arrive = resolve));
    if (cmd === "save_settings") saved.push((args as { settings: unknown }).settings);
    return Promise.resolve();
  });
  render(<SettingsPanel onClose={() => {}} initialTab="look" />);
  fireEvent.change(screen.getByLabelText("글꼴"), { target: { value: "Fira Code" } });
  arrive({ ...mockSettings, terminalFontSize: 17, theme: "light" });
  const save = screen.getByRole("button", { name: "저장" }) as HTMLButtonElement;
  await waitFor(() => expect(save.disabled).toBe(false));
  fireEvent.click(save);
  await waitFor(() => expect(saved).toHaveLength(1));
  expect(saved[0]).toMatchObject({ terminalFont: "Fira Code", terminalFontSize: 17, theme: "light" });
});

test("워크플로 탭은 있고 옵시디언 탭은 없다(홈으로 이동)", () => {
  render(<SettingsPanel onClose={() => {}} />);
  expect(screen.getByRole("button", { name: "워크플로" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "옵시디언" })).toBeNull();
});

test("워크플로 사용 토글을 저장하면 onSaved로 알린다", async () => {
  const onSaved = vi.fn();
  const { invoke } = await import("@tauri-apps/api/core");
  vi.mocked(invoke).mockImplementation((cmd: string) => Promise.resolve(cmd === "get_settings" ? mockSettings : undefined));
  render(<SettingsPanel onClose={() => {}} initialTab="workflow" onSaved={onSaved} />);
  const save = screen.getByRole("button", { name: "저장" }) as HTMLButtonElement;
  await waitFor(() => expect(save.disabled).toBe(false));
  fireEvent.click(screen.getByLabelText("워크플로 사용"));
  fireEvent.click(save);
  await waitFor(() => expect(onSaved).toHaveBeenCalledWith(expect.objectContaining({ workflowEnabled: false })));
});
