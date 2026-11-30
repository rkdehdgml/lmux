// @vitest-environment jsdom
import { render, cleanup } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import { Sidebar } from "./Sidebar";
import type { StoredState } from "./api";

afterEach(() => cleanup());

const state: StoredState = {
  projects: [
    { id: "p1", name: "알파", path: "C:\\a", kind: "git", defaultShell: "pwsh", defaultAgent: "claude" },
    { id: "p2", name: "베타", path: "C:\\b", kind: "git", defaultShell: "pwsh", defaultAgent: "claude" },
  ],
  sessions: [
    { id: "s1", projectId: "p1", name: "첫째", shell: "pwsh", agent: "claude", customCommand: "" },
    { id: "s2", projectId: "p1", name: "둘째", shell: "pwsh", agent: "claude", customCommand: "" },
    { id: "s3", projectId: "p2", name: "셋째", shell: "pwsh", agent: "claude", customCommand: "" },
  ],
  layout: null,
  savedLayouts: [],
};

test("세션은 자기 프로젝트의 들여쓰기 묶음 안에 있다", () => {
  const { container } = render(
    <Sidebar
      state={state} runs={{}} hooks={{}} shells={[]} visible={[]} places={{}}
      onDragStart={() => () => {}} onSelect={() => {}} onAddProject={() => {}}
      onNewSession={() => {}} onRemoveProject={() => {}} onDeleteSession={() => {}}
    />,
  );
  const groups = [...container.querySelectorAll(".project")].map((p) =>
    [...p.querySelectorAll(".project-children > .sess-wrap .sess-name")].map((n) => n.textContent),
  );
  expect(groups).toEqual([["첫째", "둘째"], ["셋째"]]);
});
