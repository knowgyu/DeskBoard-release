import { describe, expect, it } from "vitest";
import { reversible, undoStack, type Step } from "./undo";

describe("undo", () => {
  it("undo returns redo and redo returns undo", async () => {
    let value = 1;
    const step = reversible(
      async () => (value = 2),
      async () => (value = 1),
    );
    value = 2;
    const back = await step();
    expect(value).toBe(1);
    const again = await (back as Step)();
    expect(value).toBe(2);
    expect(again).toBe(step);
  });
  it("a new change forgets redo", () => {
    const redo = { current: [async () => {}] as Step[] };
    const stack = undoStack(redo);
    stack.push(async () => {});
    expect(redo.current).toEqual([]);
    Array.prototype.push.call(stack, async () => {});
    expect(stack.length).toBe(2);
  });
});
