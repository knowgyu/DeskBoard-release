// 한 창 안에서 서로 모르는 화면끼리 주고받는 신호. 이벤트 이름은 여기에만 있다.
const on = (name: string, f: (e: Event) => void) => {
  addEventListener(name, f);
  return () => removeEventListener(name, f);
};
const SLOTS = "deskboard:slots";
/** 시간표를 다른 곳에서 바꿨다. 시간표 패널이 다시 읽는다. */
export const slotsChanged = () => void dispatchEvent(new Event(SLOTS));
export const onSlotsChanged = (f: () => void) => on(SLOTS, f);

const FILES = "deskboard:files";
/** 편집기: 쓰고 있는 메모에 파일을 붙였다. 판이 맡으면 true. */
export const pasteBeside = (memo: string) => !dispatchEvent(new CustomEvent(FILES, { detail: memo, cancelable: true }));
/** 판: 맡을 메모면 f가 바로(기다리기 전에) true를 준다. */
export const onPasteBeside = (f: (memo: string) => boolean) =>
  on(FILES, (e) => f((e as CustomEvent<string>).detail) && e.preventDefault());
