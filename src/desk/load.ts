import { api } from "../ipc";
import { keeper } from "../memo/keep";
import { convert } from "../memo/convert";
import type { Memo } from "../model";

/** 하루를 불러온다. 메모 파일이 밖에서 바뀌었거나 없어졌으면 맞춘다(FR-61). */
export async function load(date?: string) {
  const d = await api.day(date);
  await sync(d.memos, d.day === d.today);
  // 아직 저장하지 못한 글은 디스크의 옛 글 대신 그대로 보인다.
  if (d.day === d.today) for (const m of d.memos) Object.assign(m, keeper.unsaved(m.id));
  return d;
}
/** 밖에서 고친 .md는 블록으로, 없어진 .md는 블록에서 다시 만든다. 지난 판은 보이기만 하고 쓰지 않는다. */
export async function sync(memos: Memo[], today: boolean) {
  // 저장을 기다리는 글이 있으면 그 저장이 먼저 정한다(밖에서 고쳤으면 새 메모로 남는다).
  const updates = memos.filter((m) => !(today && keeper.unsaved(m.id)) && (today ? m.md_changed || m.md_missing : m.md_changed && !m.blocks.length));
  if (!updates.length) return;
  const to = await convert();
  for (const m of updates) {
    // 하나를 못 맞춰도 판은 열린다.
    try {
      const blocks = m.md_missing ? m.blocks : to.blocks(m.md);
      const md = m.md_missing ? to.markdown(blocks) : m.md;
      if (today) Object.assign(m, { md_missing: undefined }, await keeper.save(m, blocks, md));
      else m.blocks = blocks;
    } catch (e) {
      console.error(e);
    }
  }
}
