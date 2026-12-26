import type { BlockNoteEditor } from "@blocknote/core";

/**
 * 편집기가 닫힌 뒤에도 마지막 화면을 알려 준다.
 * 서식 도구와 "/" 메뉴는 편집기가 닫힌 다음에 자기 키 입력 듣기를 거두는데,
 * 그때 편집기는 화면이 없다며 오류를 던지고 React가 창을 통째로 비웠다(BlockNote 0.41.1).
 */
export function keepView(editor: BlockNoteEditor<any, any, any>) {
  const tiptap = editor._tiptapEditor;
  let last: typeof tiptap.view | undefined;
  Object.defineProperty(editor, "prosemirrorView", {
    configurable: true,
    get() {
      // 화면이 없을 때 tiptap의 view는 읽으면 오류를 던지는 껍데기다.
      if (!tiptap.isDestroyed) return (last = tiptap.view);
      return last ?? tiptap.view;
    },
  });
}
