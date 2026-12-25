import { expect, test } from "vitest";
import type { Block, Memo } from "../model";
import { check } from "./check";
import { createKeeper, RETRYING } from "./keep";

const item = (id: string) => ({ id, type: "checkListItem", props: { checked: false }, content: id, children: [] }) as Block;
const memo = { id: "m", md: "* [ ] a\n* [ ] b", blocks: [item("a"), item("b")] } as unknown as Memo;
const on = (m: Memo) => m.blocks.filter((b) => b.props?.checked).map((b) => b.id);
/** 화면(shown)과 느리거나 거절하는 디스크. */
function board(fail?: () => string | undefined) {
  const s = { shown: memo, disk: memo.md };
  const keep = createKeeper({
    async send(m, blocks, md) {
      await new Promise((r) => setTimeout(r, 15));
      const why = fail?.();
      if (why) throw why;
      if (m.md !== s.disk) throw "밖에서 고친 메모가 있어요";
      s.disk = md;
      return { ...m, blocks, md };
    },
    hold: async () => {},
  });
  const press = (id: string, done = () => {}) => check(s.shown, id, (m) => (s.shown = m), done, keep);
  return { s, press };
}

test("FR02_저장이_끝나기_전에_이어_누른_체크도_둘_다_남는다", async () => {
  const { s, press } = board();
  const first = press("a");
  expect(on(s.shown)).toEqual(["a"]);
  const second = press("b");
  await first;
  expect(on(s.shown)).toEqual(["a", "b"]);
  await second;
  expect(on(s.shown)).toEqual(["a", "b"]);
  expect(s.disk).toBe("* [x] a\n* [x] b");
});
test("FR02_저장할_수_없는_체크는_화면에서도_되돌린다", async () => {
  const { s, press } = board(() => "편집 잠금을 먼저 풀어 주세요");
  let done = 0;
  await expect(press("a", () => done++)).rejects.toContain("편집 잠금");
  expect(on(s.shown)).toEqual([]);
  expect(done).toBe(0);
});
test("FR08_잠깐_막힌_체크는_화면에_남고_되돌리기에도_적는다", async () => {
  let n = 0;
  const { s, press } = board(() => (n++ ? undefined : "저장할 수 없어요"));
  let done = 0;
  await expect(press("a", () => done++)).rejects.toBe(RETRYING);
  expect(on(s.shown)).toEqual(["a"]);
  expect(done).toBe(1);
  await expect.poll(() => s.disk, { timeout: 2000 }).toBe("* [x] a\n* [ ] b");
});
