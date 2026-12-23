import { api } from "../ipc";
import { convert } from "../memo/convert";
import type { Memo } from "../model";

/** 하루를 불러온다. 메모 파일이 밖에서 바뀌었거나 없어졌으면 맞춘다(FR-61). */
export async function load(date?: string) {
  const d = await api.day(date);
  await sync(d.memos, d.day === d.today);
  return d;
}
/** 밖에서 고친 .md는 블록으로, 없어진 .md는 블록에서 다시 만든다. 지난 판은 보이기만 하고 쓰지 않는다. */
export async function sync(memos: Memo[], today: boolean) {
  const updates = memos.filter((m) => (today ? m.md_changed || m.md_missing : m.md_changed && !m.blocks.length));
  if (!updates.length) return;
  const to = await convert();
  for (const m of updates) {
    // 하나를 못 맞춰도 판은 열린다.
    try {
      const blocks = m.md_missing ? m.blocks : to.blocks(m.md);
      const md = m.md_missing ? to.markdown(blocks) : m.md;
      if (today) Object.assign(m, { md_missing: undefined }, await api.save(m, blocks, md));
      else m.blocks = blocks;
    } catch (e) {
      console.error(e);
    }
  }
}
