import { describe, expect, it } from "vitest";
import { createHistory, reversible, type Step } from "./undo";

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
  const counter = () => {
    const h = createHistory();
    const s = { n: 0 };
    const add = (by: number) => {
      s.n += by;
      h.record(async () => (s.n += by), async () => (s.n -= by));
    };
    return { h, s, add };
  };
  it("goes back and forth in order", async () => {
    const { h, s, add } = counter();
    add(1);
    add(10);
    await h.undo();
    expect(s.n).toBe(1);
    await h.undo();
    await h.undo();
    expect(s.n).toBe(0);
    await h.redo();
    await h.redo();
    expect(s.n).toBe(11);
    await h.undo();
    expect(s.n).toBe(1);
  });
  it("a new change forgets redo", async () => {
    const { h, s, add } = counter();
    add(1);
    await h.undo();
    add(5);
    await h.redo();
    expect(s.n).toBe(5);
  });
  it("tells whether anything happened since", async () => {
    const { h, add } = counter();
    const seen = new Set([h.turn()]);
    for (const act of [() => add(1), h.undo, h.redo, h.forget]) {
      await act();
      seen.add(h.turn());
    }
    expect(seen.size).toBe(5);
  });
  it("a change made while an undo is still running forgets that redo", async () => {
    const h = createHistory();
    let done = () => {};
    let n = 0;
    h.record(async () => void n++, () => new Promise<void>((r) => (done = r)));
    const undoing = h.undo();
    h.record(async () => {}, async () => {});
    done();
    await undoing;
    await h.redo();
    expect(n).toBe(0);
  });
  it("two quick undos can both be redone", async () => {
    const { h, s, add } = counter();
    add(1);
    add(10);
    await Promise.all([h.undo(), h.undo()]);
    await h.redo();
    await h.redo();
    expect(s.n).toBe(11);
  });
  it("a failed step stays, on either side", async () => {
    const h = createHistory();
    let fail = true;
    let runs = 0;
    const step = async () => {
      if (fail) throw Error("잠금");
      runs++;
    };
    h.record(step, step);
    await expect(h.undo()).rejects.toThrow("잠금");
    fail = false;
    await h.undo();
    fail = true;
    await expect(h.redo()).rejects.toThrow("잠금");
    fail = false;
    await h.redo();
    expect(runs).toBe(2);
  });
  it("forget clears both sides", async () => {
    const { h, s, add } = counter();
    add(1);
    add(1);
    await h.undo();
    h.forget();
    await h.undo();
    await h.redo();
    expect(s.n).toBe(1);
  });
});
