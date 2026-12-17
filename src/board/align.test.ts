import { expect, test } from "vitest";
import { align } from "./align";
const boxes = [
  { id: "a", x: 0, y: 10, w: 200, h: 100 },
  { id: "b", x: 300, y: 150, w: 160, h: 80 },
  { id: "c", x: 600, y: 410, w: 240, h: 120 },
];
test("FR66_edges_center_size_grid", () => {
  expect(align(boxes, "left")[1].x).toBe(0);
  expect(align(boxes, "center")[1].x).toBe(340);
  expect(align(boxes, "right")[1].x).toBe(680);
  expect(align(boxes, "top")[1].y).toBe(10);
  expect(align(boxes, "middle")[1].y).toBe(230);
  expect(align(boxes, "bottom")[1].y).toBe(450);
  expect(align(boxes, "width")[1].w).toBe(240);
  expect(align(boxes, "height")[1].h).toBe(120);
  expect(align(boxes, "grid")[2]).toMatchObject({ x: 0, y: 154 });
  expect(boxes[1].x).toBe(300);
});
test("FR66_equal_gaps_and_skip_locks", () => {
  expect(align(boxes, "across")[1].x).toBe(320);
  expect(align(boxes, "down")[1].y).toBe(220);
  const mixed = [{ ...boxes[0], editLock: true }, ...boxes.slice(1)];
  expect(align(mixed, "left")).toEqual([
    { id: "b", x: 300 },
    { id: "c", x: 300 },
  ]);
  expect(align(mixed, "down")).toEqual([]);
});
