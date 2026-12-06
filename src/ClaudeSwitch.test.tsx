// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";

vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock("./api", () => ({
  api: {
    claudeSwitchList: vi.fn(),
    claudeSwitchRegister: vi.fn(() => Promise.resolve("a@x.com")),
    claudeSwitchRequest: vi.fn(() => Promise.resolve()),
    claudeSwitchCancel: vi.fn(() => Promise.resolve()),
  },
}));
import { api } from "./api";
import ClaudeSwitch, { scopeLabel } from "./ClaudeSwitch";

const info = (over = {}) => ({ scope: "default", current: "a@x.com", saved: ["a@x.com", "b@x.com"], pending: null, sessions: 2, switching: false, waiting: 0, ...over });

describe("ClaudeSwitch", () => {
  beforeEach(() => vi.mocked(api.claudeSwitchList).mockResolvedValue([info()]));
  afterEach(() => { cleanup(); vi.clearAllMocks(); });

  test("범위 이름", () => {
    expect(scopeLabel("default")).toBe("Windows");
    expect(scopeLabel("wsl:Ubuntu")).toBe("WSL · Ubuntu");
  });

  test("전환 버튼은 안내를 먼저 보이고, 예약해야 요청한다", async () => {
    render(<ClaudeSwitch onNotice={() => {}} />);
    fireEvent.click(await screen.findByText("b@x.com(으)로 전환"));
    expect(screen.getByText(/모두 끝나면 자동으로 전환/)).toBeTruthy();
    expect(api.claudeSwitchRequest).not.toHaveBeenCalled();
    fireEvent.click(screen.getByText("전환 예약"));
    await waitFor(() => expect(api.claudeSwitchRequest).toHaveBeenCalledWith("default", "b@x.com"));
  });

  test("지금 바로 전환은 기다리지 않는 요청(now=true)을 보낸다", async () => {
    render(<ClaudeSwitch onNotice={() => {}} />);
    fireEvent.click(await screen.findByText("b@x.com(으)로 전환"));
    fireEvent.click(screen.getByText("지금 바로 전환"));
    await waitFor(() => expect(api.claudeSwitchRequest).toHaveBeenCalledWith("default", "b@x.com", true));
  });

  test("전환 중이면 진행 막대를 보이고 버튼은 숨긴다", async () => {
    vi.mocked(api.claudeSwitchList).mockResolvedValue([info({ switching: true })]);
    render(<ClaudeSwitch onNotice={() => {}} />);
    expect(await screen.findByText(/계정 전환 중/)).toBeTruthy();
    expect(screen.getByRole("progressbar")).toBeTruthy();
    expect(screen.queryByText("현재 계정 등록")).toBeNull();
  });

  test("대기 중이면 남은 대화 수를 알려 준다", async () => {
    vi.mocked(api.claudeSwitchList).mockResolvedValue([info({ pending: "b@x.com", waiting: 3 })]);
    render(<ClaudeSwitch onNotice={() => {}} />);
    expect(await screen.findByText(/끝나지 않은 대화 3개/)).toBeTruthy();
  });

  test("안내에서 취소하면 요청하지 않는다", async () => {
    render(<ClaudeSwitch onNotice={() => {}} />);
    fireEvent.click(await screen.findByText("b@x.com(으)로 전환"));
    fireEvent.click(screen.getByText("취소"));
    expect(api.claudeSwitchRequest).not.toHaveBeenCalled();
    expect(screen.queryByText("전환 예약")).toBeNull();
  });

  test("대기 중이면 예약 취소만 보인다", async () => {
    vi.mocked(api.claudeSwitchList).mockResolvedValue([info({ pending: "b@x.com" })]);
    render(<ClaudeSwitch onNotice={() => {}} />);
    fireEvent.click(await screen.findByText("예약 취소"));
    await waitFor(() => expect(api.claudeSwitchCancel).toHaveBeenCalledWith("default"));
    expect(screen.queryByText("현재 계정 등록")).toBeNull();
  });

  test("등록한 계정이 하나뿐이면 등록 방법을 안내한다", async () => {
    vi.mocked(api.claudeSwitchList).mockResolvedValue([info({ saved: ["a@x.com"] })]);
    render(<ClaudeSwitch onNotice={() => {}} />);
    expect(await screen.findByText(/이 PC에만 저장돼요/)).toBeTruthy();
  });

  test("현재 계정이 이미 등록돼 있으면 등록 버튼 대신 등록됨을 보이고, 아니면 버튼을 보인다", async () => {
    vi.mocked(api.claudeSwitchList).mockResolvedValue([info()]);
    render(<ClaudeSwitch onNotice={() => {}} />);
    expect(await screen.findByText("현재 계정 등록됨")).toBeTruthy();
    expect(screen.queryByText("현재 계정 등록")).toBeNull();
    cleanup();
    vi.mocked(api.claudeSwitchList).mockResolvedValue([info({ saved: ["b@x.com"] })]);
    render(<ClaudeSwitch onNotice={() => {}} />);
    fireEvent.click(await screen.findByText("현재 계정 등록"));
    await waitFor(() => expect(api.claudeSwitchRegister).toHaveBeenCalledWith("default"));
  });

  test("로그아웃했어도 보관 계정이 있으면 보이고, 아무것도 없으면 그리지 않는다", async () => {
    vi.mocked(api.claudeSwitchList).mockResolvedValue([info({ current: null })]);
    const shown = render(<ClaudeSwitch onNotice={() => {}} />);
    expect(await shown.findByText("로그아웃됨")).toBeTruthy();
    cleanup();
    vi.mocked(api.claudeSwitchList).mockResolvedValue([info({ current: null, saved: [] })]);
    const { container } = render(<ClaudeSwitch onNotice={() => {}} />);
    await waitFor(() => expect(api.claudeSwitchList).toHaveBeenCalled());
    expect(container.innerHTML).toBe("");
  });
});
