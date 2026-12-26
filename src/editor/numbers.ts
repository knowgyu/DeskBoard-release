import { createBlockNoteExtension } from "@blocknote/core";
import type { Node } from "@tiptap/pm/model";
import { Plugin } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";

/**
 * 안에 다른 줄을 품은 번호 줄에도 번호를 붙인다.
 * BlockNote 0.41.1은 번호를 줄이 아니라 "줄 + 그 안쪽"에 붙이려다 버려서, 그런 줄은 쓰는 동안 "."만 보인다.
 */
function numbers(doc: Node) {
  const found: Decoration[] = [];
  doc.descendants((group, at) => {
    if (group.type.name !== "blockGroup") return group.type.name === "blockContainer";
    let n = 0;
    group.forEach((block, offset) => {
      const line = block.firstChild;
      if (line?.type.name !== "numberedListItem") return void (n = 0);
      n = n ? n + 1 : line.attrs.start || 1;
      const from = at + 1 + offset + 1; // blockGroup과 blockContainer를 여는 자리
      if (block.childCount > 1) found.push(Decoration.node(from, from + line.nodeSize, { "data-index": String(n) }));
    });
    return true;
  });
  return DecorationSet.create(doc, found);
}
export const listNumbers = () =>
  createBlockNoteExtension({
    key: "list-numbers",
    plugins: [
      new Plugin<DecorationSet>({
        state: {
          init: (_, state) => numbers(state.doc),
          apply: (tr, now) => (tr.docChanged ? numbers(tr.doc) : now),
        },
        props: {
          decorations(state) {
            return this.getState(state);
          },
        },
      }),
    ],
  });
