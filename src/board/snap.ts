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
/** 크기 자석(FR-03): `edge`("e", "nw" 등)로 끄는 가장자리를 다른 메모의 가장자리에,
 *  또는 메모 크기를 다른 메모와 같은 크기에 붙인다. 반대쪽 가장자리는 그대로 둔다. */
export function snapResize(rect: Rect, edge: string, others: Rect[], zoom: number, alt: boolean) {
  const guides: Guide[] = [];
  const out = { ...rect, guides };
  if (alt) return out;
  for (const axis of ["x", "y"] as const) {
    const size = axis === "x" ? "w" : "h";
    const [lo, hi] = axis === "x" ? ["w", "e"] : ["n", "s"];
    const end = edge.includes(hi);
    if (!end && !edge.includes(lo)) continue;
    // 움직이는 가장자리와 움직이지 않는 가장자리.
    const fixed = end ? rect[axis] : rect[axis] + rect[size];
    const moving = end ? rect[axis] + rect[size] : rect[axis];
    let best = 8 / zoom,
      at = moving;
    function tryAt(target: number) {
      const d = Math.abs(target - moving);
      if (d >= best) return;
      best = d;
      at = target;
    }
    for (const o of others) {
      tryAt(o[axis]);
      tryAt(o[axis] + o[size]);
      tryAt(end ? fixed + o[size] : fixed - o[size]);
    }
    if (at === moving) continue;
    out[axis] = end ? fixed : at;
    out[size] = Math.abs(at - fixed);
    guides.push({ axis, at, gap: false });
  }
  return out;
}
