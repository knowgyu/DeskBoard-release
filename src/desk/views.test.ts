import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { createViews } from "./views";

// 타입에 없는 node의 process.
const node = (globalThis as any).process;
const at = (x: number, zoom = 1) => ({ x, y: 0, zoom });
let sent: string[];
let fail = false;
const make = () =>
  createViews(async (day, v) => {
    if (fail) throw "저장할 수 없어요";
    sent.push(day + ":" + v.x);
  });
beforeEach(() => {
  vi.useFakeTimers();
  sent = [];
  fail = false;
});
afterEach(() => vi.useRealTimers());

it("이어서 움직이면 마지막 자리만 한 번 저장한다", async () => {
  const v = make();
  v.seen("d1", at(0));
  for (let i = 1; i <= 24; i++) {
    v.put("d1", at(i));
    await vi.advanceTimersByTimeAsync(30);
  }
  await vi.advanceTimersByTimeAsync(300);
  expect(sent).toEqual(["d1:24"]);
});
it("바뀌지 않은 자리와 제자리로 돌아온 것은 저장하지 않는다", async () => {
  const v = make();
  v.seen("d1", at(0));
  for (let i = 0; i < 20; i++) v.put("d1", at(0));
  v.put("d1", at(5));
  v.put("d1", at(0));
  await v.flush();
  await vi.advanceTimersByTimeAsync(300);
  expect(sent).toEqual([]);
});
it("끄기 전과 날이 바뀔 때 기다리지 않고 그날 것으로 보낸다", async () => {
  const v = make();
  v.put("d1", at(1));
  v.put("d2", at(2));
  expect(sent).toEqual(["d1:1"]);
  await v.flush();
  expect(sent).toEqual(["d1:1", "d2:2"]);
});
it("실패한 자리는 저장된 것으로 치지 않는다", async () => {
  const seen: unknown[] = [];
  const on = (e: unknown) => void seen.push(e);
  node.on("unhandledRejection", on);
  const v = make();
  fail = true;
  v.put("d1", at(1));
  await v.flush();
  fail = false;
  v.put("d1", at(1));
  await v.flush();
  vi.useRealTimers();
  await new Promise((r) => setTimeout(r, 5));
  node.off("unhandledRejection", on);
  expect(sent).toEqual(["d1:1"]);
  expect(seen).toEqual(["저장할 수 없어요"]);
});
