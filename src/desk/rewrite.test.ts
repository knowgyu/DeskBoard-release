import { expect, test } from "vitest";
import type { Block, Memo } from "../model";
import { CHANGED, createRewrite, SKIPPED } from "./rewrite";
import { createHistory } from "./undo";

const block = (content: string, type = "bulletListItem"): Block[] => [{ id: "b", type, content }];
function desk(md = "- 하나") {
  const s = { m: { id: "m", md, blocks: block(md) } as Memo, fail: 0 };
  const history = createHistory();
  const save = async (m: Memo, blocks: Block[], md: string) => {
    if (s.fail-- > 0) throw "저장할 수 없어요";
    // 저장하고 다시 읽으면 키 순서가 달라진다.
    s.m = { ...m, md, blocks: blocks.map((b) => Object.fromEntries(Object.entries(b).reverse()) as Block) };
  };
  return { s, history, write: (md: string) => (s.m = { ...s.m, md, blocks: block(md) }), rewrite: createRewrite({ now: () => s.m, save, history }) };
}
const DONE = "* [ ] 하나";

test("FR70 바꾼 뒤 더 쓰지 않으면 되돌리기와 다시 하기가 오간다", async () => {
  const { s, history, rewrite } = desk();
  await rewrite(s.m, block("하나", "checkListItem"), DONE);
  for (let i = 0; i < 2; i++) {
    expect([s.m.md, s.m.blocks[0].type]).toEqual([DONE, "checkListItem"]);
    await history.undo();
    expect([s.m.md, s.m.blocks[0].type]).toEqual(["- 하나", "bulletListItem"]);
    await history.redo();
  }
});
test("FR70 새 글을 만드는 동안 고친 글은 덮지 않는다", async () => {
  const { s, history, write, rewrite } = desk();
  const seen = s.m;
  write("다시 쓴 문장");
  await expect(rewrite(seen, block("하나", "checkListItem"), DONE)).rejects.toBe(CHANGED);
  await history.undo();
  expect(s.m.md).toBe("다시 쓴 문장");
});
test("FR70 나중에 쓴 글은 덮지 않고 그 단계만 건너뛰어, 다음에 누르면 그 앞의 일을 되돌린다", async () => {
  const { s, history, write, rewrite } = desk();
  let x = 1;
  history.record(async () => (x = 1), async () => (x = 0));
  await rewrite(s.m, block("하나", "checkListItem"), DONE);
  write(s.m.md + "\n더 쓴 줄");
  await expect(history.undo()).rejects.toThrow(SKIPPED);
  // 건너뛴다고 알리는 때에는 다른 것도 바꾸지 않는다.
  expect(x).toBe(1);
  await history.undo();
  expect(x).toBe(0);
  await history.redo();
  await history.redo();
  expect(x).toBe(1);
  expect(s.m.md).toContain("더 쓴 줄");
});
test("FR70 다시 하기도 글이 바뀐 단계만 건너뛰고 그 뒤의 일을 다시 한다", async () => {
  const { s, history, write, rewrite } = desk();
  let x = 1;
  await rewrite(s.m, block("하나", "checkListItem"), DONE);
  history.record(async () => (x = 1), async () => (x = 0));
  await history.undo();
  await history.undo();
  write(s.m.md + "\n더 쓴 줄");
  await expect(history.redo()).rejects.toThrow(SKIPPED);
  expect(x).toBe(0);
  await history.redo();
  expect(x).toBe(1);
  expect(s.m.md).toContain("더 쓴 줄");
});
test("FR70 글자는 같고 서식만 바꿔도 덮지 않는다", async () => {
  const { s, history, rewrite } = desk();
  await rewrite(s.m, block("하나", "checkListItem"), DONE);
  s.m = { ...s.m, blocks: [{ ...s.m.blocks[0], props: { textColor: "red" } }] };
  await expect(history.undo()).rejects.toThrow(SKIPPED);
});
test("FR70 막힌 되돌리기는 다시 할 수 있고, 뒤에서 저장됐으면 그대로 끝난다", async () => {
  const { s, history, write, rewrite } = desk();
  const first = s.m;
  await rewrite(s.m, block("하나", "checkListItem"), DONE);
  s.fail = 1;
  await expect(history.undo()).rejects.toBe("저장할 수 없어요");
  s.m = first;
  await history.undo();
  expect(s.m.md).toBe("- 하나");
  await history.redo();
  s.fail = 1;
  await expect(history.undo()).rejects.toBe("저장할 수 없어요");
  write("막힌 사이 쓴 글");
  await expect(history.undo()).rejects.toThrow(SKIPPED);
  expect(s.m.md).toBe("막힌 사이 쓴 글");
});
