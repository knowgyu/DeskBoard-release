export type Rect = { x: number; y: number; w: number; h: number };
/** r에서 covers에 가린 곳을 뺀 나머지를 겹치지 않는 네모들로 나눈다(FR-74).
 *  넣은 창의 작은 화면은 늘 맨 위에 그려지므로, 메모나 메뉴에 가릴 곳은 아예 그리지 않는다. */
export function uncovered(r: Rect, covers: Rect[]): Rect[] {
  let left = r.w > 0 && r.h > 0 ? [r] : [];
  for (const c of covers) {
    left = left.flatMap((a) => {
      const x1 = Math.max(a.x, c.x), y1 = Math.max(a.y, c.y);
      const x2 = Math.min(a.x + a.w, c.x + c.w), y2 = Math.min(a.y + a.h, c.y + c.h);
      if (x2 <= x1 || y2 <= y1) return [a];
      return [
        { x: a.x, y: a.y, w: a.w, h: y1 - a.y },
        { x: a.x, y: y2, w: a.w, h: a.y + a.h - y2 },
        { x: a.x, y: y1, w: x1 - a.x, h: y2 - y1 },
        { x: x2, y: y1, w: a.x + a.w - x2, h: y2 - y1 },
      ].filter((p) => p.w >= 1 && p.h >= 1);
    });
  }
  return left;
}
