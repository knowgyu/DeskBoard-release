import { test, expect } from "vitest";
import { times } from "./time";
test("FR36_clock", () => {
  expect(times("16:00 16시 오후 3시 3시 반 15시 30분")).toEqual([
    960, 900, 210, 930,
  ]);
  expect(times("오전 12시 오후 12시 13시 반 25시 15:61 123시")).toEqual([
    0, 720, 810,
  ]);
  expect(times("오후 2시 5분, 17:30, 오후 2시 반")).toEqual([845, 1050, 870]);
});
