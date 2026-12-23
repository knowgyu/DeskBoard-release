import type { Desk } from "./desk";

/** 이 방향으로 스크롤할 수 있는, 가장 가까운 메모 안쪽 요소(긴 글, 가로로 긴 코드). */
function scroller(from: HTMLElement, across: boolean) {
  for (let el: HTMLElement | null = from; el && el.tagName !== "MAIN"; el = el.parentElement) {
    const style = getComputedStyle(el);
    const can = across
      ? /auto|scroll/.test(style.overflowX) && el.scrollWidth > el.clientWidth
      : /auto|scroll/.test(style.overflowY) && el.scrollHeight > el.clientHeight;
    if (can) return el;
  }
}
/** 휠은 판을 옮기고 Ctrl+휠은 확대한다. 스크롤할 수 있는 메모 위에서는 끝까지 가도 그 안만 움직인다. */
export function wheel(e: WheelEvent, desk: Desk) {
  const target = e.target as HTMLElement;
  if (!target.closest("main") || target.closest(".edit, aside")) return;
  const { v, z } = desk;
  if (e.ctrlKey) {
    e.preventDefault();
    return desk.zoom(z * Math.exp(-e.deltaY * 0.002), e.clientX, e.clientY);
  }
  // 가로 휠(MX Master 엄지 휠)과 Shift+휠은 가로 방향이다.
  const across = e.shiftKey || Math.abs(e.deltaX) > Math.abs(e.deltaY);
  const inner = scroller(target, across);
  if (!inner) {
    e.preventDefault();
    return desk.view({ ...v, x: v.x - e.deltaX, y: v.y - e.deltaY });
  }
  if (across && e.shiftKey && !e.deltaX) {
    // Shift+휠은 브라우저가 가로로 바꿔 주지 않을 수 있어 직접 옮긴다.
    e.preventDefault();
    inner.scrollLeft += e.deltaY;
  }
}
