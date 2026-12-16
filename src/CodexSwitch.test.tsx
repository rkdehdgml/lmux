// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";

vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock("./api", () => ({
  api: {
    codexSwitchList: vi.fn(),
    codexSwitchRegister: vi.fn(() => Promise.resolve("a@x.com")),
    codexSwitchRequest: vi.fn(() => Promise.resolve()),
    codexSwitchCancel: vi.fn(() => Promise.resolve()),
    claudeSwitchList: vi.fn(),
    getSettings: vi.fn(),
    saveSettings: vi.fn(() => Promise.resolve()),
  },
}));
import { listen } from "@tauri-apps/api/event";
import { api } from "./api";
import CodexSwitch from "./CodexSwitch";

const key = "API 키 …1234"; // 화면 이름
const A = "aaaa0000"; // 내부 키(지문)
const K = "kkkk1111";
const labels = { [A]: "a***@x.com", [K]: key };
const info = (over = {}) => ({ scope: "wsl:U", current: A, saved: [A, K], labels, pending: null, sessions: 1, switching: false, waiting: 0, blocked: null, ...over });

describe("CodexSwitch", () => {
  let stored: Record<string, unknown> = {};
  beforeEach(() => {
    vi.mocked(api.codexSwitchList).mockResolvedValue([info()]);
    stored = {};
    vi.mocked(api.getSettings).mockImplementation(() => Promise.resolve({ ...stored } as never));
    vi.mocked(api.saveSettings).mockImplementation((s) => {
      stored = { ...s };
      return Promise.resolve();
    });
  });
  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  test("Codex 목록을 읽고 Codex 변경 이벤트를 듣는다(Claude 것은 부르지 않는다)", async () => {
    render(<CodexSwitch onNotice={() => {}} />);
    expect(await screen.findByText("Codex 계정 전환")).toBeTruthy();
    expect(screen.getByText("WSL · U")).toBeTruthy();
    expect(api.claudeSwitchList).not.toHaveBeenCalled();
    expect(vi.mocked(listen).mock.calls.map((c) => c[0])).toContain("codex-switch-changed");
  });

  test("API 키 계정으로 예약·지금 바로 전환을 보낸다", async () => {
    render(<CodexSwitch onNotice={() => {}} />);
    fireEvent.click(await screen.findByText(`${key}(으)로 전환`));
    expect(screen.getByText("codex resume")).toBeTruthy();
    expect(screen.getByText(`${key} 계정으로 전환할까요?`)).toBeTruthy();
    fireEvent.click(screen.getByText("전환 예약"));
    await waitFor(() => expect(api.codexSwitchRequest).toHaveBeenCalledWith("wsl:U", K));
    fireEvent.click(await screen.findByText(`${key}(으)로 전환`));
    fireEvent.click(screen.getByText("지금 바로 전환"));
    await waitFor(() => expect(api.codexSwitchRequest).toHaveBeenCalledWith("wsl:U", K, true));
  });

  test("API 키로 로그인돼 있으면 그 계정은 등록됨으로 보이고 화면에는 가린 이름만 나온다", async () => {
    vi.mocked(api.codexSwitchList).mockResolvedValue([info({ current: K })]);
    render(<CodexSwitch onNotice={() => {}} />);
    expect(await screen.findByText("현재 계정 등록됨")).toBeTruthy();
    expect(screen.queryByText(`${key}(으)로 전환`)).toBeNull();
    expect(screen.getByText("a***@x.com(으)로 전환")).toBeTruthy();
    expect(screen.getAllByText(key).length).toBeGreaterThan(0);
    expect(screen.queryByText(K)).toBeNull();
  });

  test("keyring 저장이면 이유를 보이고 전환·등록 단추를 숨긴다", async () => {
    vi.mocked(api.codexSwitchList).mockResolvedValue([info({ blocked: "keyring에 저장하도록 설정돼 있어요" })]);
    render(<CodexSwitch onNotice={() => {}} />);
    expect(await screen.findByText(/keyring에 저장/)).toBeTruthy();
    expect(screen.queryByText(/\(으\)로 전환/)).toBeNull();
    expect(screen.queryByText("현재 계정 등록")).toBeNull();
  });

  test("등록 안내는 codex login을 알려 주고, 등록을 요청한다", async () => {
    vi.mocked(api.codexSwitchList).mockResolvedValue([info({ saved: [] })]);
    render(<CodexSwitch onNotice={() => {}} />);
    expect(await screen.findByText("codex login")).toBeTruthy();
    fireEvent.click(screen.getByText("현재 계정 등록"));
    await waitFor(() => expect(api.codexSwitchRegister).toHaveBeenCalledWith("wsl:U"));
  });

  test("자동 전환 켜기는 Codex 항목만 바꾼다", async () => {
    stored = { autoSwitchClaude: true };
    render(<CodexSwitch onNotice={() => {}} />);
    const box = (await screen.findByLabelText(/한도 도달 시 자동 전환/)) as HTMLInputElement;
    await waitFor(() => expect(api.getSettings).toHaveBeenCalled());
    expect(box.checked).toBe(false);
    fireEvent.click(box);
    await waitFor(() => expect(stored).toEqual({ autoSwitchClaude: true, autoSwitchCodex: true }));
    fireEvent.click(await screen.findByText(`${key} · 잠시 빼기`));
    await waitFor(() => expect(stored.autoSwitchPaused).toEqual([`codex|wsl:U|${K}`]));
  });
});
