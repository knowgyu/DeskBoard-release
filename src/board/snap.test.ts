import { test, expect } from "vitest";
import { snap } from "./snap";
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
