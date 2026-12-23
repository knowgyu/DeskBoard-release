import type { Rect } from "./snap";

/** 끄는 가장자리(edge: "e", "nw" 등)를 dx, dy만큼 옮긴 모양. 반대쪽 가장자리는 그대로다. */
export function pull(r: Rect, edge: string, dx: number, dy: number): Rect {
  const out = { x: r.x, y: r.y, w: r.w, h: r.h };
  if (edge.includes("e")) out.w += dx;
  if (edge.includes("w")) (out.x += dx), (out.w -= dx);
  if (edge.includes("s")) out.h += dy;
  if (edge.includes("n")) (out.y += dy), (out.h -= dy);
  return out;
}
const width = (n: number) => Math.min(1600, Math.max(160, n));
const height = (n: number) => Math.max(64, Math.min(2400, n));
/** 같이 고른 메모 하나를 grow만큼 늘이고 줄인다. same을 주면 그 크기와 near 안쪽일 때 똑같이 맞춘다.
 *  바뀌는 값만 준다. */
export function stretch(r: Rect, edge: string, grow: { w: number; h: number }, same?: { w: number; h: number }, near = 0) {
  const snapTo = (n: number, to?: number) => (to != null && Math.abs(n - to) < near ? to : n);
  const out: Partial<Rect> = {};
  if (/[ew]/.test(edge)) out.w = width(snapTo(r.w + grow.w, same?.w));
  if (/[sn]/.test(edge)) out.h = height(snapTo(r.h + grow.h, same?.h));
  if (edge.includes("w")) out.x = r.x + r.w - out.w!;
  if (edge.includes("n")) out.y = r.y + r.h - out.h!;
  return out;
}
