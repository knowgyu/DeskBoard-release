import { useLayoutEffect, useState, useRef } from "react";
import type Editor from "./Editor";
import type { Memo } from "../model";
import { api } from "../ipc";
import { keeper } from "../memo/keep";
import type { Caret } from "../memo/caret";
let ready: typeof Editor | undefined;
let inputs = 0;
const load = () => import("./Editor").then((m) => (ready = m.default));
/** 입력칸 첫머리의 "[] " 또는 "[ ] "는 체크박스 줄로 바꾼다. */
const todo = (s: string) => /^\[ ?\]\s/.test(s);
export function first(s: string) {
  return todo(s)
    ? { type: "checkListItem", props: { checked: false }, content: s.replace(/^\[ ?\]\s/, "") }
    : { type: "paragraph", content: s };
}
/** 입력칸의 여러 줄은 줄마다 블록이 된다(한 문단에 줄바꿈을 넣으면 편집기가 붙여 버린다). */
export function lines(s: string) {
  return s.split(/\r?\n/).map(first);
}
/** lines()와 같은 모양의 Markdown. */
export function linesMd(s: string) {
  return s
    .split(/\r?\n/)
    .map((l) => (todo(l) ? "- [ ] " + l.replace(/^\[ ?\]\s/, "") : l))
    .join("\n\n");
}
export function Entry({
  memo,
  start,
  at,
  changed,
}: {
  memo: Memo;
  start: number;
  /** 두 번 눌러 고칠 때 누른 자리. */
  at?: Caret;
  changed: (m: Memo) => void;
}) {
  const [Full, set] = useState(() => ready);
  const [composing, compose] = useState(false);
  const draft = useRef("");
  const handedOff = useRef(false);
  // 빈 문단 하나뿐일 때만 가벼운 입력칸으로 시작한다(할 일 메모는 바로 편집기).
  const empty =
    !memo.md &&
    memo.blocks.length === 1 &&
    (memo.blocks[0].type ?? "paragraph") === "paragraph" &&
    !memo.blocks[0].content;
  useLayoutEffect(() => {
    let live = true;
    if (!Full) {
      if (empty) void api.metric("input" + ++inputs, performance.now() - start);
      void load().then((Editor) => {
        if (live) set(() => Editor);
      });
    }
    return () => {
      live = false;
      if (!handedOff.current && draft.current) {
        const blocks = lines(draft.current).map((b, i) =>
          i ? (b as any) : { ...memo.blocks[0], ...b },
        );
        const md = linesMd(draft.current);
        changed({ ...memo, blocks, md });
        void keeper.save(memo, blocks, md, true);
      }
    };
  }, []);
  if (Full && !composing) {
    handedOff.current = true;
    return (
      <Full memo={memo} changed={changed} start={start} at={at} draft={draft.current} />
    );
  }
  return empty ? (
    <textarea
      className="quick"
      autoFocus
      rows={1}
      onCompositionStart={() => compose(true)}
      onCompositionEnd={() => compose(false)}
      onInput={(e) => (draft.current = e.currentTarget.value)}
    />
  ) : null;
}
