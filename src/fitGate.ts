/**
 * 경계선을 끄는 동안에는 터미널 크기 맞추기를 멈추고, 놓을 때 한 번만 맞춘다.
 * 끄는 중 프레임마다 크기를 보내면 Claude·Codex 같은 화면이 중간 크기마다 다시 그려져 겹쳐 깨진다.
 */
let holds = 0;
const waiting = new Set<() => void>();

export const fitHeld = () => holds > 0;

export function holdFit() {
  holds += 1;
}

export function releaseFit() {
  holds = Math.max(0, holds - 1);
  if (holds === 0) waiting.forEach((fit) => fit());
}

/** 멈췄던 크기 맞추기를 다시 해야 할 때 불린다. 해제 함수를 돌려준다. */
export function onFitRelease(fit: () => void) {
  waiting.add(fit);
  return () => void waiting.delete(fit);
}
