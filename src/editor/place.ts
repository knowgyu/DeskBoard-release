import type { BlockNoteEditor } from "@blocknote/core";
import type { Caret } from "../memo/caret";

/** 커서를 누른 글자에 둔다. 누른 자리가 없으면(Enter·F2로 시작) 글 끝에 둔다. */
export function place(editor: BlockNoteEditor<any, any, any>, at?: Caret) {
  let n = -1;
  let found = false;
  if (at)
    editor.prosemirrorState.doc.descendants((node, pos) => {
      if (found) return false;
      if (node.type.name !== "blockContainer" || ++n !== at.block) return true;
      found = true;
      let start = pos + 2; // blockContainer와 그 안의 글 블록을 여는 자리
      let inside = node.firstChild;
      if (at.cell !== undefined) {
        let cells = -1;
        node.firstChild?.descendants((t, p) => {
          if (!/^table(Cell|Header)$/.test(t.type.name)) return true;
          if (++cells === at.cell) {
            inside = t;
            start = pos + 2 + p + 1;
          }
          return false;
        });
      }
      const texts: { from: number; size: number }[] = [];
      inside?.descendants((t, p) => {
        // 한 블록 안의 줄바꿈은 글에서는 한 글자다.
        if (t.isText || t.type.name === "hardBreak") texts.push({ from: start + p, size: t.nodeSize });
      });
      if (!texts.length && at.cell !== undefined) editor._tiptapEditor.commands.setTextSelection(start + 1); // 빈 칸
      else if (!texts.length) editor.setTextCursorPosition(node.attrs.id, "start");
      else {
        let tail = at.tail;
        let i = texts.length - 1;
        while (i > 0 && tail > texts[i].size) tail -= texts[i--].size;
        editor._tiptapEditor.commands.setTextSelection(texts[i].from + Math.max(0, texts[i].size - tail));
      }
      return false;
    });
  if (found) return;
  // 편집기는 끝에 늘 빈 줄을 하나 둔다. 이어 쓸 자리는 그 앞의 마지막 글이다.
  const blocks = editor.document;
  let last = blocks[blocks.length - 1];
  const filler = last.type === "paragraph" && !last.children.length && Array.isArray(last.content) && !last.content.length;
  if (filler && blocks.length > 1) last = blocks[blocks.length - 2];
  while (last.children.length) last = last.children[last.children.length - 1];
  editor.setTextCursorPosition(last, "end");
}
