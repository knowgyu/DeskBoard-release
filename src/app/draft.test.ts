import { describe, expect, it } from "vitest";
import { createLine, rebase } from "./draft";

describe("설정 초안 (#23)", () => {
  const base = { url: "a", tidyMinute: 480, ok: true };
  it("저장하는 사이 고친 칸만 남긴다", () => {
    const sent = { ...base, tidyMinute: 540 };
    const saved = { url: "a/", tidyMinute: 540, ok: false };
    expect(rebase(sent, sent, saved)).toEqual(saved);
    expect(rebase({ ...sent, tidyMinute: 600 }, sent, saved)).toEqual({ url: "a/", tidyMinute: 600, ok: false });
  });
  it("실패하면 이 저장이 바꾼 칸만 되돌린다", () => {
    const sent = { ...base, url: "b" };
    expect(rebase({ ...sent, tidyMinute: 600 }, sent, base)).toEqual({ ...base, tidyMinute: 600 });
  });
  it("앞의 저장이 늦거나 실패해도 차례를 지킨다", async () => {
    const line = createLine();
    const log: string[] = [];
    let slow = () => {};
    const a = line.run(() => new Promise<void>((_, no) => (slow = () => (log.push("a"), no(Error("막힘"))))));
    const b = line.run(async () => void log.push("b"));
    await Promise.resolve();
    expect(log).toEqual([]);
    slow();
    await expect(a).rejects.toThrow("막힘");
    await b;
    await line.idle();
    expect(log).toEqual(["a", "b"]);
  });
});
