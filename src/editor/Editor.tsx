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
import { keeper } from "../memo/keep";
import { lines } from "./Entry";
import { place } from "./place";
import { keepView } from "./last";
import { listNumbers } from "./numbers";
import type { Caret } from "../memo/caret";
import { copyImage } from "../memo/clip";
import { pasteBeside } from "../signals";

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
  at,
  changed,
  draft,
}: {
  at?: Caret;
  draft: string;
  memo: Memo;
  start: number;
  changed: (m: Memo) => void;
}) {
  const blobs = useRef<string[]>([]);
  const editor = useCreateBlockNote({
    dictionary: ko,
    extensions: [listNumbers()],
    initialContent: draft
      ? (lines(draft) as any)
      : memo.blocks.length
        ? (memo.blocks as any)
        : undefined,
    uploadFile: (file) => api.upload(memo.id, file),
    resolveFileUrl: async (url) => {
      if (!url.startsWith("../images/")) return "";
      const src = await api.image(memo.id, url);
      blobs.current.push(src);
      return src;
    },
  });
  const kept = useRef<typeof editor>();
  if (kept.current !== editor) keepView((kept.current = editor));
  // 편집기가 받아 간 blob: 주소는 편집이 끝나면 놓아 준다.
  useEffect(
    () => () => {
      for (const src of blobs.current) URL.revokeObjectURL(src);
    },
    [],
  );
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
    void keeper.save(before, blocks, md, true);
  }
  useEffect(() => {
    if (draft) {
      editor.setTextCursorPosition(editor.document[editor.document.length - 1], "end");
      dirty.current = true;
      timer.current = window.setTimeout(flush, 700);
    } else place(editor, at);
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
    if (e.nativeEvent.isComposing || e.ctrlKey || e.altKey) return;
    // 코드 블록이 맨 위(맨 아래)면 위(아래) 방향키로 블록 밖에 새 줄을 만든다.
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      const pos = editor.getTextCursorPosition();
      const b = pos.block as any;
      if (b?.type !== "codeBlock") return;
      const up = e.key === "ArrowUp";
      if (up ? pos.prevBlock : pos.nextBlock) return;
      const sel = editor.prosemirrorState.selection.$from;
      const text = sel.parent.textContent;
      const before = text.slice(0, sel.parentOffset);
      const after = text.slice(sel.parentOffset);
      // 첫 줄(마지막 줄)에 있을 때만.
      if (up ? before.includes("\n") : after.includes("\n")) return;
      e.preventDefault();
      e.stopPropagation();
      const [p] = editor.insertBlocks([{ type: "paragraph" }], b, up ? "before" : "after");
      editor.setTextCursorPosition(p, "start");
      return;
    }
    if (e.key !== "Enter" || e.shiftKey) return;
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
  /** 편집 중에 이미지 블록만 골라 복사하면, 경로 글 대신 실제 이미지를 클립보드에 넣는다. */
  function copy(e: React.ClipboardEvent) {
    let picked: any[] = [];
    try {
      picked = (editor.getSelection()?.blocks as any[]) ?? [editor.getTextCursorPosition().block];
    } catch {
      return;
    }
    const url = picked.length === 1 && picked[0]?.type === "image" ? picked[0].props?.url : "";
    if (!url?.startsWith("../images/")) return;
    e.preventDefault();
    e.stopPropagation();
    void api.imageBlob(memo.id, url).then(copyImage);
  }
  /** 파일은 글 안에 넣을 수 없다. 판이 옆에 파일 메모로 놓는다(그림 파일만이면 글 안에 넣는다). */
  function paste(e: React.ClipboardEvent) {
    const files = Array.from(e.clipboardData.files);
    if (e.clipboardData.getData("text/plain") || files.every((f) => f.type.startsWith("image/"))) return;
    e.preventDefault();
    e.stopPropagation();
    if (!pasteBeside(memo.id)) window.alert("파일은 판에 붙여 주세요.");
  }
  return (
    <div className="editor-host" onKeyDownCapture={fence} onCopyCapture={copy} onPasteCapture={paste}>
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
