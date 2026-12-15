import type { Point } from "../model";
export type Rect = Point & { w: number; h: number };
export type Guide = { axis: "x" | "y"; at: number; gap: boolean };
export function snap(rect: Rect, others: Rect[], zoom: number, alt: boolean) {
  const guides: Guide[] = [];
  const out = { ...rect, guides };
  if (alt) return out;
  for (const axis of ["x", "y"] as const) {
    const size = axis === "x" ? "w" : "h";
    let best = 8 / zoom,
      guide: Guide | undefined;
    out[axis] = Math.round(rect[axis] / 8) * 8;
    function tryAt(target: number, offset: number, gap = false) {
      const d = Math.abs(target - offset - rect[axis]);
      if (d > best) return;
      best = d;
      out[axis] = target - offset;
      guide = { axis, at: target, gap };
    }
    for (const o of others) {
      for (const f of [0, 0.5, 1]) tryAt(o[axis] + f * o[size], f * rect[size]);
      for (const g of [0, 24]) {
        tryAt(o[axis] + o[size] + g, 0, !!g);
        tryAt(o[axis] - g, rect[size], !!g);
      }
    }
    if (guide) guides.push(guide);
  }
  return out;
}
