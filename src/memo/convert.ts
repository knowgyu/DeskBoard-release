import type { Block } from "../model";

/** Markdown과 블록을 서로 바꾼다. 편집기 라이브러리가 커서 쓸 때 한 번만 읽는다(Q41). */
export async function convert() {
  const { BlockNoteEditor } = await import("@blocknote/core");
  const editor = BlockNoteEditor.create();
  return {
    blocks: (md: string) => editor.tryParseMarkdownToBlocks(md) as Block[],
    markdown: (blocks: Block[]) => editor.blocksToMarkdownLossy(blocks as never) as string,
    /** 첫 줄이 머리글인 표. */
    table(rows: string[][]) {
      const content = { type: "tableContent", headerRows: 1, rows: rows.map((cells) => ({ cells })) };
      const ed = BlockNoteEditor.create({ initialContent: [{ type: "table", content }] as never });
      return { blocks: ed.document as Block[], md: ed.blocksToMarkdownLossy() as string };
    },
  };
}
