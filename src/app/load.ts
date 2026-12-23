import { api } from "../ipc";
import type { Block, Memo } from "../model";

/** 하루를 불러온다. 오늘이면 밖에서 고친 .md를 메모에 맞춘다(FR-61). */
export async function load(date?: string) {
  const d = await api.day(date);
  if (d.day !== d.today) return d;
  await sync(d.memos);
  return d;
}
/** 밖에서 .md를 고친 메모의 블록을 다시 만든다. */
export async function sync(memos: Memo[]) {
  const updates = memos.filter((m) => m.md_changed);
  if (updates.length) {
    const { BlockNoteEditor } = await import("@blocknote/core");
    const parser = BlockNoteEditor.create();
    for (const m of updates) {
      const blocks = parser.tryParseMarkdownToBlocks(m.md) as Block[];
      Object.assign(m, await api.save(m, blocks, m.md));
    }
  }
}
