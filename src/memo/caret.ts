/** 글에서 누른 자리: 몇 번째 블록의, 블록 끝에서 몇 글자 앞인지.
 *  편집기는 줄 배치가 조금 달라서 화면 좌표로는 다른 줄에 떨어질 수 있다.
 *  끝에서 세는 것은 그린 글에만 "•"나 "1."이 앞에 붙어 있어서다. */
export type Caret = {
  block: number;
  tail: number;
  /** 표에서 몇 번째 칸인지. tail은 그 칸 안에서 센다. */
  cell?: number;
};

const within = (v: number, a: number, b: number) => Math.max(a, Math.min(b, v));

/** root 안에 그린 글(render.tsx의 data-block)에서 화면 좌표에 가장 가까운 자리. */
export function caretAt(root: Element, x: number, y: number): Caret | undefined {
  const rects = Array.from(root.querySelectorAll("[data-block]"), (el) => ({ el, r: el.getBoundingClientRect() }));
  if (!rects.length) return;
  // 글 아래 빈 곳이나 줄 사이를 눌렀으면 가장 가까운 블록으로 본다.
  const far = ({ r }: (typeof rects)[number]) => Math.max(r.top - y, y - r.bottom, 0);
  const block = rects.reduce((best, a, i) => (far(a) < far(rects[best]) ? i : best), 0);
  const { el, r } = rects[block];
  const hit = document.caretRangeFromPoint(within(x, r.left + 1, r.right - 1), within(y, r.top + 1, r.bottom - 1));
  if (!hit || !el.contains(hit.startContainer)) return { block, tail: 0 };
  const from = hit.startContainer;
  const td = (from instanceof Element ? from : from.parentElement)?.closest("td,th");
  const rest = document.createRange();
  rest.selectNodeContents(td ?? el);
  rest.setStart(from, hit.startOffset);
  const cell = td ? Array.from(el.querySelectorAll("td,th")).indexOf(td) : undefined;
  return { block, tail: rest.toString().length, cell };
}
