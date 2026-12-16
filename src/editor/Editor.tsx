import { useEffect, useRef } from "react";
import {
  useCreateBlockNote,
  FormattingToolbarController,
  FormattingToolbar,
  CreateLinkButton,
  BasicTextStyleButton,
  SuggestionMenuController,
  getDefaultReactSlashMenuItems,
} from "@blocknote/react";
import { BlockNoteView } from "@blocknote/mantine";
import { ko } from "@blocknote/core/locales";
import { filterSuggestionItems } from "@blocknote/core";
import "@blocknote/mantine/style.css";
import type { Block, Memo } from "../model";
import { api } from "../ipc";
import { first } from "./Entry";

import "./editor.css";
const keys = [
  "heading",
  "heading_2",
  "heading_3",
  "paragraph",
  "bullet_list",
  "numbered_list",
  "check_list",
  "quote",
  "code_block",
  "image",
  "table",
] as const;
const titles = new Set<string>(keys.map((k) => ko.slash_menu[k].title));
let count = 0;
export default function Editor({
  memo,
  start,
  changed,
  draft,
}: {
  draft: string;
  memo: Memo;
  start: number;
  changed: (m: Memo) => void;
}) {
  const editor = useCreateBlockNote({
    dictionary: ko,
    initialContent: draft
      ? [first(draft) as any]
      : memo.blocks.length
        ? (memo.blocks as any)
        : undefined,
    uploadFile: (file) => api.upload(memo.id, file),
    resolveFileUrl: async (url) =>
      url.startsWith("../images/") ? api.image(memo.id, url) : "",
  });
  const latest = useRef(memo);
  const timer = useRef<number>();
  const dirty = useRef(false);
  function flush() {
    clearTimeout(timer.current);
    if (!dirty.current) return;
    dirty.current = false;

    const blocks = editor.document as Block[];
    const md = editor.blocksToMarkdownLossy();
    const before = latest.current;
    latest.current = { ...before, blocks, md };
    changed(latest.current);
    void api.save(before, blocks, md);
  }
  useEffect(() => {
    if (draft) {
      editor.setTextCursorPosition(editor.document[0], "end");
      dirty.current = true;
      timer.current = window.setTimeout(flush, 700);
    }
    const n = ++count;
    function focus() {
      editor.domElement?.focus();
      editor.focus();
      if (editor.domElement?.contains(document.activeElement))
        void api.metric("edit" + n, performance.now() - start);
      else if (performance.now() - start < 1000)
        frame = requestAnimationFrame(focus);
    }
    let frame = 0;
    focus();
    const unsub = editor.onChange(() => {
      // 문단 첫머리에 "[] " 또는 "[ ] "를 치면 체크박스 줄로 바꾼다.
      const b = editor.getTextCursorPosition().block as any;
      const c = b?.content;
      if (
        b?.type === "paragraph" &&
        Array.isArray(c) &&
        c[0]?.type === "text" &&
        /^\[ ?\]\s/.test(c[0].text)
      ) {
        const rest = [{ ...c[0], text: c[0].text.replace(/^\[ ?\]\s/, "") }, ...c.slice(1)].filter(
          (i: any) => i.type !== "text" || i.text,
        );
        editor.updateBlock(b, { type: "checkListItem", props: { checked: false }, content: rest } as any);
        editor.setTextCursorPosition(b.id, "end");
      }
      dirty.current = true;
      clearTimeout(timer.current);
      timer.current = window.setTimeout(flush, 700);
    });
    return () => {
      cancelAnimationFrame(frame);
      unsub();
      flush();
    };
  }, []);
  /** "```" 또는 "```bash" 줄에서 Enter: 그 줄을 코드 블록으로 바꾸고 커서를 블록 안에 둔다. */
  function fence(e: React.KeyboardEvent) {
    if (e.key !== "Enter" || e.shiftKey || e.ctrlKey || e.altKey || e.nativeEvent.isComposing) return;
    const b = editor.getTextCursorPosition().block as any;
    const c = b?.content;
    if (b?.type !== "paragraph" || !Array.isArray(c) || c.length > 1) return;
    const m = /^```([\w+#-]*)$/.exec(c[0]?.text ?? (c.length ? "x" : ""));
    if (!m) return;
    e.preventDefault();
    e.stopPropagation();
    editor.updateBlock(b, {
      type: "codeBlock",
      props: m[1] ? { language: m[1] } : {},
      content: [],
    } as any);
    editor.setTextCursorPosition(b.id, "start");
  }
  return (
    <div className="editor-host" onKeyDownCapture={fence}>
    <BlockNoteView
      editor={editor}
      theme={
        document.documentElement.dataset.theme === "dark" ? "dark" : "light"
      }
      formattingToolbar={false}
      slashMenu={false}
      sideMenu={false}
      emojiPicker={false}
    >
      <SuggestionMenuController
        triggerCharacter="/"
        getItems={async (q) =>
          filterSuggestionItems(
            getDefaultReactSlashMenuItems(editor).filter((i) =>
              titles.has(i.title),
            ),
            q,
          )
        }
      />
      <FormattingToolbarController
        formattingToolbar={() => (
          <FormattingToolbar>
            {(["bold", "italic", "strike", "code"] as const).map((s) => (
              <BasicTextStyleButton key={s} basicTextStyle={s} />
            ))}
            <CreateLinkButton />
          </FormattingToolbar>
        )}
      />
    </BlockNoteView>
    </div>
  );
}
