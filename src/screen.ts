/** 가운데에 무엇이 보이는지. `term`은 터미널, 나머지는 터미널 위를 덮는 화면이다(왼쪽 메뉴에서 고른다). */
export type Page = "home" | "wf" | "ob";
export type Screen = "term" | Page;
/** `leaving`: 저장하지 않은 노트를 두고 가려던 화면. 있는 동안 노트 위에서 버릴지 묻는다. */
export type ScreenState = { at: Screen; leaving?: Page };

/** 화면을 바꾼다. `dirty`는 옵시디언에 저장하지 않은 글이 있는지. */
export function goTo(to: Screen, dirty: boolean): ScreenState {
  // 터미널로 갈 때는 묻지 않는다. 노트를 숨겨 둔 채 남겨서 잃지 않는다.
  if (dirty && (to === "home" || to === "wf")) return { at: "ob", leaving: to };
  return { at: to };
}

/** 왼쪽 메뉴를 눌렀을 때: 켜진 것을 한 번 더 누르면 터미널로 돌아간다. */
export function press(now: ScreenState, to: Page, dirty: boolean): ScreenState {
  // 이탈을 묻는 동안 옵시디언을 누르면 계속 편집한다는 뜻이다.
  if (now.at === to && !now.leaving) return { at: "term" };
  return goTo(to, dirty);
}

/** 실제로 보일 화면. 설정에서 워크플로를 끄면(`menus`가 거짓) 숨긴 메뉴의 화면 대신 홈을 보인다. */
export function screenOf(now: ScreenState, menus: boolean): Screen {
  return !menus && (now.at === "wf" || now.at === "ob") ? "home" : now.at;
}
