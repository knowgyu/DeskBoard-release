import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Block, Memo } from "../model";
import { createKeeper, MOVED, RETRYING } from "./keep";

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());
const memo = (md: string) => ({ id: "m", md, blocks: [] }) as unknown as Memo;
const none: Block[] = [];
/** 디스크 흉내: expected(m.md)가 다르면 거절한다. fail이 있으면 그 횟수만큼 막힌다. */
function disk(md: string) {
  const d = { md, fail: 0, landed: false, calls: 0, gone: "" };
  const send = async (m: Memo, _: Block[], next: string) => {
    d.calls++;
    if (d.gone) throw d.gone;
    if (d.fail) {
      d.fail--;
      // 복구 기록까지는 쓰고 멈추면, 다음에 읽을 때 그 글이 들어가 있다.
      if (d.landed) d.md = next;
      throw "저장할 수 없어요";
    }
    if (m.md !== d.md) throw "밖에서 고친 메모가 있어요";
    d.md = next;
    return { ...m, md: next };
  };
  const held: Record<string, unknown> = {};
  const hold = async (id: string, v: unknown) => void (v ? (held[id] = v) : delete held[id]);
  return { d, held, ...createKeeper({ send, hold }) };
}

test("FR08 한 번 막힌 뒤에 쓴 글도 저장된다", async () => {
  const k = disk("처음");
  k.d.fail = 1;
  await expect(k.save(memo("처음"), none, "처음 하나")).rejects.toBe(RETRYING);
  // 화면은 이미 "처음 하나"를 들고 있다.
  await k.save(memo("처음 하나"), none, "처음 하나 둘");
  expect(k.d.md).toBe("처음 하나 둘");
  expect(k.unsaved("m")).toBeUndefined();
});
test("FR08 더 쓰지 않아도 될 때까지 다시 하고, 되면 알린다", async () => {
  const k = disk("처음");
  const back = vi.fn();
  k.onRecovered(back);
  k.d.fail = 3;
  await expect(k.save(memo("처음"), none, "끝")).rejects.toBe(RETRYING);
  expect(k.unsaved("m")?.md).toBe("끝");
  await vi.advanceTimersByTimeAsync(1600);
  expect(k.d.md).toBe("처음");
  expect(back).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(2100);
  expect(k.d.md).toBe("끝");
  expect(back).toHaveBeenCalledTimes(1);
  const { calls } = k.d;
  await vi.advanceTimersByTimeAsync(120000);
  expect(k.d.calls).toBe(calls);
});
test("FR08 실패했다고 했지만 디스크에 들어간 글 위에도 이어 쓴다", async () => {
  const k = disk("처음");
  Object.assign(k.d, { fail: 1, landed: true });
  await expect(k.save(memo("처음"), none, "하나")).rejects.toBe(RETRYING);
  await k.save(memo("하나"), none, "하나 둘");
  expect(k.d.md).toBe("하나 둘");
});
test("FR61 밖에서 고친 글은 덮지 않고, 내 글을 남길 곳이 없으면 쥐고 있는다", async () => {
  const k = disk("처음");
  k.d.fail = 1;
  await expect(k.save(memo("처음"), none, "내 글")).rejects.toBe(RETRYING);
  k.d.md = "밖에서 쓴 글";
  await expect(k.save(memo("내 글"), none, "내 글 더")).rejects.toBe(RETRYING);
  await vi.advanceTimersByTimeAsync(120000);
  expect(k.d.md).toBe("밖에서 쓴 글");
  expect(k.held.m).toMatchObject({ md: "내 글 더" });
});
test("FR08 이어서 부른 저장은 차례로 들어간다", async () => {
  const k = disk("");
  await Promise.all([k.save(memo(""), none, "a"), k.save(memo("a"), none, "ab"), k.save(memo("ab"), none, "abc")]);
  expect(k.d.md).toBe("abc");
});
test("FR08 막힌 글은 옆 파일에 적어 두고, 꺼졌다 켜면 이어서 저장한다", async () => {
  const k = disk("처음");
  k.d.fail = 99;
  await expect(k.save(memo("처음"), none, "하나")).rejects.toBe(RETRYING);
  await expect(k.save(memo("하나"), none, "하나 둘")).rejects.toBe(RETRYING);
  await k.settle();
  expect(k.held.m).toMatchObject({ disk: "처음", md: "하나 둘" });
  const next = disk("처음");
  await next.restore(k.held as never);
  expect(next.d.md).toBe("하나 둘");
  await next.settle();
  expect(next.unsaved("m")).toBeUndefined();
});
test("FR08 저장되면 옆 파일의 글을 지운다", async () => {
  const k = disk("처음");
  k.d.fail = 1;
  await expect(k.save(memo("처음"), none, "하나")).rejects.toBe(RETRYING);
  await k.settle();
  expect(k.held.m).toBeDefined();
  await vi.advanceTimersByTimeAsync(600);
  await k.settle();
  expect(k.held.m).toBeUndefined();
});
test("FR61 기다리는 동안 밖(또는 AI)에서 고쳤으면 그 글은 두고 내 글은 새 메모로 남긴다", async () => {
  const k = disk("처음");
  const saved: string[] = [];
  k.onHomeless(async (w) => (saved.push(w.md), memo(w.md)));
  k.d.fail = 1;
  await expect(k.save(memo("처음"), none, "내 글")).rejects.toBe(RETRYING);
  k.d.md = "AI가 고친 글";
  await expect(k.save(memo("내 글"), none, "내 글 더")).rejects.toBe(MOVED);
  expect([k.d.md, saved]).toEqual(["AI가 고친 글", ["내 글 더"]]);
  await k.settle();
  expect(k.held.m).toBeUndefined();
  expect(k.unsaved("m")).toBeUndefined();
});
test("FR61 체크박스처럼 손으로 치지 않은 것은 밖에서 고친 글이 있다고만 알린다", async () => {
  const k = disk("밖에서 쓴 글");
  const rescue = vi.fn(async () => memo(""));
  k.onHomeless(rescue);
  await expect(k.save(memo("처음"), none, "내 글")).rejects.toMatch("밖에서 고친");
  expect(rescue).not.toHaveBeenCalled();
});
test("FR61 손으로 친 글은 막힌 적이 없어도 새 메모로 남기고, 이어 친 글도 그 메모로 간다", async () => {
  const k = disk("밖에서 쓴 글");
  const made: string[] = [];
  k.onHomeless(async (w, into) => {
    if (into) made[+into.id] = w.md;
    else made.push(w.md);
    return { ...memo(w.md), id: into?.id ?? String(made.length - 1) };
  });
  await expect(k.save(memo("처음"), none, "내 글", true)).rejects.toBe(MOVED);
  await expect(k.save(memo("내 글"), none, "내 글 더", true)).rejects.toBe(MOVED);
  expect([k.d.md, made]).toEqual(["밖에서 쓴 글", ["내 글 더"]]);
});
test("FR09 기다리는 동안 지운 메모는 되살릴 때 새 글로 저장된다", async () => {
  const k = disk("처음");
  k.d.fail = 1;
  await expect(k.save(memo("처음"), none, "새 글")).rejects.toBe(RETRYING);
  k.d.gone = "지운 메모예요";
  await vi.advanceTimersByTimeAsync(120000);
  const { calls } = k.d;
  await vi.advanceTimersByTimeAsync(120000);
  expect(k.d.calls).toBe(calls);
  k.d.gone = "";
  await k.revived("m");
  expect(k.d.md).toBe("새 글");
});
test("FR08 새 메모로도 못 남기면 될 때까지 다시 한다", async () => {
  const k = disk("처음");
  let ok = false;
  const saved: string[] = [];
  k.onHomeless(async (w) => {
    if (!ok) throw "저장할 수 없어요";
    saved.push(w.md);
    return memo(w.md);
  });
  k.d.gone = "보드에 없는 메모예요";
  await expect(k.save(memo("처음"), none, "넘어간 글")).rejects.toBe(RETRYING);
  const p = k.save(memo("처음"), none, "넘어간 글 더");
  ok = true;
  await expect(p).rejects.toBe(MOVED);
  expect(saved).toEqual(["넘어간 글 더"]);
});
