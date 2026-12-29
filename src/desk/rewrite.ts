import type { Memo } from "../model";
import { Stale, type History } from "./undo";

export const CHANGED = "그 사이 글이 바뀌어 적용하지 않았어요";
export const SKIPPED = "그 사이 글이 바뀌어 이 단계는 건너뛰었어요";
type Text = Pick<Memo, "blocks" | "md">;
/** 키 순서와 빈 값은 저장하고 다시 읽으면 달라진다. 그것만 다르면 같은 글이다. */
const plain = (v: unknown): string =>
  JSON.stringify(v, (_, x) => (x && typeof x === "object" && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort(([a], [b]) => (a < b ? -1 : 1))) : x));
const same = (a: Text, b: Text) => a.md === b.md && plain(a.blocks) === plain(b.blocks);

/**
 * 메모 글을 통째로 바꾸고 되돌리기에 적는다.
 * from은 새 글을 만들 때 본 글이다. 지금 글이 그것과 다르면 그 뒤에 쓴 글을 지우게 되므로 쓰지 않고 알린다(#27, #28).
 * 되돌리기·다시 하기에서 그러면 그 단계만 건너뛴다. 알리기만 하고 앞의 일까지 이어서 되돌리지는 않는다.
 * 바로 앞이 "새 메모"면 한 번에 메모가 통째로 휴지통에 가기 때문이다.
 * now: 화면의 메모에 아직 저장하지 못한 글까지 얹은 것.
 */
export function createRewrite({ now, save, history }: {
  now: (id: string) => Memo | undefined;
  save: (m: Memo, blocks: Memo["blocks"], md: string) => Promise<unknown>;
  history: Pick<History, "record">;
}) {
  async function swap(id: string, from: Text, to: Text, changed: unknown = CHANGED) {
    const m = now(id);
    // 막혔다가 뒤에서 저장된 뒤 다시 누른 경우: 이미 그 글이다.
    if (m && same(m, to)) return;
    if (!m || !same(m, from)) throw changed;
    await save(m, to.blocks, to.md);
  }
  return async (from: Memo, blocks: Memo["blocks"], md: string) => {
    const [before, after] = [{ blocks: from.blocks, md: from.md }, { blocks, md }];
    await swap(from.id, before, after);
    const skip = new Stale(SKIPPED);
    history.record(() => swap(from.id, before, after, skip), () => swap(from.id, after, before, skip));
  };
}
