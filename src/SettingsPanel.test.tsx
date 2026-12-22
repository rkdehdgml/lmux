// @vitest-environment jsdom
import { vi, test, expect, beforeEach, afterEach } from "vitest";
import { render, screen, cleanup, fireEvent, waitFor, act } from "@testing-library/react";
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

/** 설정을 읽어 온 뒤 글꼴을 바꾸고 저장 단추를 돌려준다. */
async function change() {
  await act(async () => {});
  fireEvent.change(screen.getByLabelText("글꼴"), { target: { value: "Fira Code" } });
  return screen.getByRole("button", { name: "저장" });
}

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
  render(<SettingsPanel onClose={() => {}} initialTab="look" />);
  fireEvent.click(await change());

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
  render(<SettingsPanel onClose={() => {}} initialTab="look" />);
  fireEvent.click(await change());
  await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("디스크 오류"));
});

test("저장한 설정을 읽어 오기 전에는 저장할 수 없다(기본값이 덮어쓰지 않게)", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  let arrive!: (s: typeof mockSettings) => void;
  vi.mocked(invoke).mockImplementation((cmd: string) =>
    cmd === "get_settings" ? new Promise((resolve) => (arrive = resolve)) : Promise.resolve(),
  );
  render(<SettingsPanel onClose={() => {}} initialTab="look" />);
  fireEvent.change(screen.getByLabelText("글꼴"), { target: { value: "Fira Code" } });
  expect(screen.queryByRole("button", { name: "저장" })).toBeNull();
  arrive(mockSettings);
  expect(await screen.findByRole("button", { name: "저장" })).toBeTruthy();
});

test("설정을 읽지 못하면 이유를 알리고 저장하지 못하게 한다", async () => {
  const { invoke } = await import("@tauri-apps/api/core");
  vi.mocked(invoke).mockImplementation((cmd: string) =>
    cmd === "get_settings" ? Promise.reject("파일이 깨졌어요") : Promise.resolve(),
  );
  render(<SettingsPanel onClose={() => {}} />);
  await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("파일이 깨졌어요"));
  expect(screen.queryByRole("button", { name: "저장" })).toBeNull();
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
  fireEvent.click(await screen.findByRole("button", { name: "저장" }));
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
  await act(async () => {}); // 설정을 읽어 온 뒤
  fireEvent.click(screen.getByLabelText("워크플로 사용"));
  fireEvent.click(screen.getByRole("button", { name: "저장" }));
  await waitFor(() => expect(onSaved).toHaveBeenCalledWith(expect.objectContaining({ workflowEnabled: false })));
});

test("바뀐 것이 있으면 Esc·✕가 닫지 않고 확인을 띄운다", async () => {
  const onClose = vi.fn();
  const { invoke } = await import("@tauri-apps/api/core");
  vi.mocked(invoke).mockImplementation((cmd: string) => Promise.resolve(cmd === "get_settings" ? mockSettings : undefined));
  render(<SettingsPanel onClose={onClose} initialTab="look" />);
  await change();
  fireEvent.keyDown(window, { key: "Escape" });
  expect(screen.getByRole("alertdialog")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "계속 편집" }));
  fireEvent.click(screen.getByRole("button", { name: "닫기" }));
  expect(screen.getByRole("alertdialog")).toBeTruthy();
  expect(onClose).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "버리고 닫기" }));
  expect(onClose).toHaveBeenCalledTimes(1);
});

test("설정을 아직 읽지 못했어도 건드린 값이 있으면 닫기 전에 묻고, 저장은 막는다", async () => {
  const onClose = vi.fn();
  const { invoke } = await import("@tauri-apps/api/core");
  vi.mocked(invoke).mockImplementation(() => new Promise(() => {}));
  render(<SettingsPanel onClose={onClose} initialTab="look" />);
  await act(async () => {});
  fireEvent.change(screen.getByLabelText("글꼴"), { target: { value: "Fira Code" } });
  fireEvent.keyDown(window, { key: "Escape" });
  expect(onClose).not.toHaveBeenCalled();
  expect((screen.getByRole("button", { name: "저장하고 닫기" }) as HTMLButtonElement).disabled).toBe(true);
});

test("저장하고 닫기 도중 또 바꾼 값이 있으면 닫지 않는다", async () => {
  const onClose = vi.fn();
  let done!: () => void;
  const { invoke } = await import("@tauri-apps/api/core");
  vi.mocked(invoke).mockImplementation((cmd: string) =>
    cmd === "get_settings" ? Promise.resolve(mockSettings) : cmd === "save_settings" ? new Promise<void>((r) => (done = r)) : Promise.resolve(undefined));
  render(<SettingsPanel onClose={onClose} initialTab="workflow" />);
  await act(async () => {});
  const toggle = screen.getByRole("checkbox");
  fireEvent.click(toggle);
  fireEvent.keyDown(window, { key: "Escape" });
  fireEvent.click(screen.getByRole("button", { name: "저장하고 닫기" }));
  fireEvent.click(toggle);
  done();
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(onClose).not.toHaveBeenCalled();
});

test("저장이 끝나기 전에는 Esc로 닫지 않는다(그 사이 되돌린 값이 사라지지 않게)", async () => {
  const onClose = vi.fn();
  let done!: () => void;
  const { invoke } = await import("@tauri-apps/api/core");
  vi.mocked(invoke).mockImplementation((cmd: string) =>
    cmd === "get_settings" ? Promise.resolve(mockSettings) : cmd === "save_settings" ? new Promise<void>((r) => (done = r)) : Promise.resolve(undefined));
  render(<SettingsPanel onClose={onClose} initialTab="workflow" />);
  await act(async () => {});
  const toggle = screen.getByRole("checkbox");
  fireEvent.click(toggle);
  fireEvent.click(screen.getByRole("button", { name: "저장" }));
  fireEvent.click(toggle); // 원래 값으로
  fireEvent.keyDown(window, { key: "Escape" });
  expect(onClose).not.toHaveBeenCalled();
  await act(async () => done());
  fireEvent.keyDown(window, { key: "Escape" });
  expect(onClose).not.toHaveBeenCalled(); // 저장된 값과 다르니 묻는다
  expect(screen.getByRole("alertdialog")).toBeTruthy();
});
