import { test, expect } from "vitest";
import { snap, snapResize } from "./snap";
const a = { x: 100, y: 100, w: 120, h: 100 },
  b = { x: 246, y: 130, w: 100, h: 50 };
test("FR03_gap", () => expect(snap(b, [a], 1, false).x).toBe(244));
test("FR03_center", () =>
  expect(snap({ ...b, x: 111 }, [a], 1, false).x).toBe(110));
test("FR03_edge_beats_grid", () =>
  expect(snap({ ...b, x: 104 }, [a], 1, false).x).toBe(100));
test("FR03_alt", () =>
  expect(snap(b, [a], 1, true)).toMatchObject({ ...b, guides: [] }));
test("FR03_zoom", () =>
  expect(snap({ ...b, x: 250 }, [a], 2, false).x).toBe(248));
// 크기 자석: 끄는 가장자리를 다른 메모의 가장자리나 같은 크기에 붙인다.
const c = { x: 400, y: 100, w: 200, h: 150 };
test("FR03_resize_edge", () =>
  // 오른쪽 가장자리 605 → c의 오른쪽 600에 붙는다.
  expect(snapResize({ x: 300, y: 300, w: 305, h: 80 }, "e", [c], 1, false)).toMatchObject({ x: 300, w: 300 }));
test("FR03_resize_same_size", () =>
  // 폭 196 → c와 같은 200.
  expect(snapResize({ x: 0, y: 300, w: 196, h: 80 }, "e", [c], 1, false).w).toBe(200));
test("FR03_resize_west_keeps_right", () => {
  // 왼쪽을 끌어 폭 203: 오른쪽 끝(503)은 그대로, 폭이 200이 된다.
  const r = snapResize({ x: 300, y: 300, w: 203, h: 80 }, "w", [c], 1, false);
  expect(r.x + r.w).toBe(503);
  expect(r.w).toBe(200);
});
test("FR03_resize_height", () =>
  expect(snapResize({ x: 0, y: 300, w: 120, h: 146 }, "se", [c], 1, false).h).toBe(150));
test("FR03_resize_alt", () =>
  expect(snapResize({ x: 0, y: 300, w: 196, h: 80 }, "e", [c], 1, true)).toMatchObject({ w: 196, guides: [] }));
