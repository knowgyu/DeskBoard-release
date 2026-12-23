import { expect, test } from "vitest";
import { uncovered } from "./cover";
const area = (rs: { w: number; h: number }[]) => rs.reduce((n, r) => n + r.w * r.h, 0);
const r = { x: 0, y: 0, w: 100, h: 100 };
test("FR74 keeps what nothing covers", () => {
  expect(uncovered(r, [])).toEqual([r]);
  expect(uncovered(r, [{ x: 200, y: 0, w: 50, h: 50 }])).toEqual([r]);
});
test("FR74 cuts covered parts without overlap", () => {
  const cut = uncovered(r, [{ x: 40, y: 40, w: 20, h: 20 }, { x: 50, y: 50, w: 100, h: 100 }]);
  expect(area(cut)).toBe(10000 - 400 - 2500 + 100);
  expect(cut.some((p) => p.x < 70 && p.x + p.w > 70 && p.y < 70 && p.y + p.h > 70)).toBe(false);
});
test("FR74 draws nothing when fully covered", () => {
  expect(uncovered(r, [{ x: -5, y: -5, w: 200, h: 200 }])).toEqual([]);
});
