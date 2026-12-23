/** Ctrl+K에 넣는 명령 한 줄. `keys`는 오른쪽에 보이는 단축키 글자. */
export type QuickCommand = {
  id: string;
  section: "프로젝트" | "대화방" | "봇" | "명령" | "설정";
  label: string;
  keys?: string;
  run: () => void;
};
