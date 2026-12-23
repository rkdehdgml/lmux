// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";

vi.mock("./api", () => ({
  api: {
    skillStatus: vi.fn(),
    skillInstall: vi.fn(() => Promise.resolve()),
    skillUninstall: vi.fn(() => Promise.resolve()),
    skillPromptPending: vi.fn(),
    skillPromptDone: vi.fn(() => Promise.resolve()),
  },
}));
import { api } from "./api";
import SetSkills from "./SetSkills";
import SkillPrompt from "./SkillPrompt";

const win = (state: "missing" | "same" | "different" | null) => ({ scope: "default", state, path: "C:\\x\\SKILL.md", error: null });
const wsl = (state: "missing" | "same" | "different" | null) => ({ scope: "wsl:Ubuntu", state, path: "/x/SKILL.md", error: null });

beforeEach(() => {
  HTMLDialogElement.prototype.showModal ||= function () { this.setAttribute("open", ""); };
  HTMLDialogElement.prototype.close ||= function () { this.removeAttribute("open"); };
});
afterEach(() => { cleanup(); vi.clearAllMocks(); });

describe("SetSkills", () => {
  test("Windows와 WSL의 상태를 따로 보이고 각각 설치한다", async () => {
    vi.mocked(api.skillStatus).mockResolvedValue([win("same"), wsl("missing")]);
    render(<SetSkills />);
    expect(await screen.findByText("설치됨")).toBeTruthy();
    expect(screen.getByText("설치 안 됨")).toBeTruthy();
    fireEvent.click(screen.getByText("설치"));
    await waitFor(() => expect(api.skillInstall).toHaveBeenCalledWith("wsl:Ubuntu"));
    expect(api.skillInstall).toHaveBeenCalledTimes(1);
  });

  test("내용이 다르면 모달로 묻고 확인해야만 덮어쓴다", async () => {
    vi.mocked(api.skillStatus).mockResolvedValue([win("different")]);
    render(<SetSkills />);
    fireEvent.click(await screen.findByText("덮어쓰기…"));
    expect(screen.getByText("같은 이름의 스킬이 이미 있어요")).toBeTruthy();
    expect(api.skillInstall).not.toHaveBeenCalled();
    fireEvent.click(screen.getByText("덮어쓰기"));
    await waitFor(() => expect(api.skillInstall).toHaveBeenCalledWith("default", true));
  });

  test("설치돼 있으면 제거를 보인다", async () => {
    vi.mocked(api.skillStatus).mockResolvedValue([win("same")]);
    render(<SetSkills />);
    fireEvent.click(await screen.findByText("제거"));
    await waitFor(() => expect(api.skillUninstall).toHaveBeenCalledWith("default"));
  });
});

describe("SkillPrompt", () => {
  test("이미 안내했거나 설치할 곳이 없으면 묻지 않는다", async () => {
    vi.mocked(api.skillPromptPending).mockResolvedValue(false);
    render(<SkillPrompt onOpenSettings={() => {}} />);
    await waitFor(() => expect(api.skillPromptPending).toHaveBeenCalled());
    expect(screen.queryByText("lmux-cli 스킬을 설치할까요?")).toBeNull();
  });

  test("고른 위치에만 설치하고 다시 묻지 않게 표시한다", async () => {
    vi.mocked(api.skillPromptPending).mockResolvedValue(true);
    vi.mocked(api.skillStatus).mockResolvedValue([win("missing"), wsl("missing")]);
    render(<SkillPrompt onOpenSettings={() => {}} />);
    await screen.findByText("lmux-cli 스킬을 설치할까요?", {}, { timeout: 4000 });
    fireEvent.click((await screen.findAllByRole("checkbox"))[0]); // Windows 선택 해제
    fireEvent.click(screen.getByText("선택한 곳에 설치"));
    await waitFor(() => expect(api.skillPromptDone).toHaveBeenCalled());
    expect(api.skillInstall).toHaveBeenCalledTimes(1);
    expect(api.skillInstall).toHaveBeenCalledWith("wsl:Ubuntu");
  });

  test("내용이 다른 위치는 고를 수 없다(덮어쓰기는 설정에서만)", async () => {
    vi.mocked(api.skillPromptPending).mockResolvedValue(true);
    vi.mocked(api.skillStatus).mockResolvedValue([win("different"), wsl("missing")]);
    render(<SkillPrompt onOpenSettings={() => {}} />);
    await screen.findByText("lmux-cli 스킬을 설치할까요?", {}, { timeout: 4000 });
    expect(((await screen.findAllByRole("checkbox"))[0] as HTMLInputElement).disabled).toBe(true);
  });
});
