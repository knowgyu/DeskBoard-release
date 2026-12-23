import { expect, test } from "vitest";
import { pull, stretch } from "./resize";

const r = { x: 100, y: 100, w: 240, h: 120 };
test("FR03_반대쪽_가장자리는_그대로", () => {
  expect(pull(r, "se", 10, 20)).toEqual({ x: 100, y: 100, w: 250, h: 140 });
  expect(pull(r, "nw", 10, 20)).toEqual({ x: 110, y: 120, w: 230, h: 100 });
  expect(stretch(r, "e", { w: 40, h: 99 })).toEqual({ w: 280 });
  expect(stretch(r, "nw", { w: 40, h: 20 })).toEqual({ w: 280, h: 140, x: 60, y: 80 });
});
test("FR03_너무_작거나_크게_되지_않는다", () => {
  expect(stretch(r, "w", { w: -500, h: 0 })).toEqual({ w: 160, x: 180 });
  expect(stretch(r, "n", { w: 0, h: -500 })).toEqual({ h: 64, y: 156 });
  expect(stretch(r, "se", { w: 9999, h: 9999 })).toEqual({ w: 1600, h: 2400 });
});
test("FR03_같이_고른_메모는_거의_같으면_같은_크기", () => {
  expect(stretch(r, "se", { w: 13, h: 0 }, { w: 260, h: 300 }, 8)).toEqual({ w: 260, h: 120 });
  expect(stretch(r, "se", { w: 13, h: 0 })).toEqual({ w: 253, h: 120 });
});
