import { colorOf } from "./rules";

type Props = { name: string; color: number; small?: boolean };

/** 봇의 이름 첫 글자를 담은 색 사각형. 이름이 늘 옆에 있어 화면 낭독기는 건너뛴다. */
export function Avatar({ name, color, small }: Props) {
  return (
    <span className={`chat-av${small ? " small" : ""}`} style={{ background: colorOf(color) }} aria-hidden="true">
      {[...name][0] ?? "?"}
    </span>
  );
}
