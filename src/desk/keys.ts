import { fit } from "../board/view";
import { colors } from "../model";
import { copy, typing } from "./clipboard";
import { LOCKED, type Desk } from "./desk";
import type { Groups } from "./groups";
import type { Memos } from "./memos";

export type KeyContext = {
  desk: Desk;
  memos: Memos;
  groups: Groups;
  find: { open: (all: boolean) => void; leave: () => void; query: string };
  /** 접힌 묶음의 id. */
  folded: Set<string>;
  help: (on: boolean | ((was: boolean) => boolean)) => void;
  closeSettings: () => void;
};
type Command = {
  /** any: 언제나, today: 지난 판이 아닐 때, board: 오늘 판이고 글을 쓰는 중이 아닐 때. */
  where: "any" | "today" | "board";
  when: (e: KeyboardEvent, k: string, c: KeyContext) => boolean;
  run: (c: KeyContext, e: KeyboardEvent) => unknown;
  /** 브라우저의 기본 동작도 그대로 둔다. */
  pass?: true;
};

const ARROWS: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
const some = (c: KeyContext) => c.desk.selected.length > 0;
const chosen = ({ desk }: KeyContext) => desk.day!.memos.filter((m) => desk.selected.includes(m.id));
const color = (e: KeyboardEvent) => colors[Number(e.key) - 1];

/** 위에서부터 처음 맞는 하나만 한다. 안내(Shortcuts.tsx)도 같이 고친다. */
const COMMANDS: Command[] = [
  { where: "any", when: (e, k) => e.ctrlKey && k === "f", run: ({ find }, e) => find.open(e.shiftKey) },
  { where: "any", when: (e) => e.ctrlKey && (e.key === "/" || e.code === "Slash"), run: ({ help }) => help((on) => !on) },
  {
    where: "any",
    pass: true,
    when: (e) => e.key === "Escape",
    run({ desk, find, help, closeSettings }) {
      help(false);
      if (!desk.editing && !find.query) desk.select([]);
      desk.edit(undefined);
      closeSettings();
      find.leave();
    },
  },
  // Ctrl+Shift+N: 체크박스 한 줄로 시작하는 할 일 메모.
  { where: "today", when: (e, k) => e.ctrlKey && k === "n", run: ({ desk, memos }, e) => memos.create(desk.middle(), "text", undefined, e.shiftKey) },
  { where: "today", when: (e) => e.ctrlKey && e.key === "0", run: ({ desk }) => desk.view(fit(desk.day!.memos)) },
  { where: "today", when: (e) => e.ctrlKey && "=+-".includes(e.key), run: ({ desk }, e) => desk.zoom(desk.z + (e.key === "-" ? -0.1 : 0.1)) },
  { where: "board", when: (e, k) => e.ctrlKey && k === "z" && !e.shiftKey, run: ({ desk }) => desk.history.undo().catch((err) => desk.say(String(err))) },
  { where: "board", when: (e, k) => e.ctrlKey && (k === "y" || k === "z"), run: ({ desk }) => desk.history.redo().catch((err) => desk.say(String(err))) },
  { where: "board", when: (e, k, c) => e.ctrlKey && k === "c" && some(c) && !getSelection()?.toString(), run: (c) => copy(c.desk, chosen(c)) },
  {
    where: "board",
    when: (e, k) => e.ctrlKey && k === "a",
    run: ({ desk, folded }) => desk.select(desk.day!.memos.filter((m) => !m.torn && !(m.group && folded.has(m.group))).map((m) => m.id)),
  },
  {
    where: "board",
    when: (e, k) => e.ctrlKey && k === "g",
    run(c, e) {
      if (!e.shiftKey) return c.groups.group(c.desk.selected);
      new Set(chosen(c).flatMap((m) => m.group ?? [])).forEach((g) => void c.groups.ungroup(g));
    },
  },
  { where: "board", when: (e, k) => e.ctrlKey && k === "d", run: (c) => some(c) && c.memos.duplicate(c.desk.selected) },
  {
    where: "board",
    when: (e, _, { desk }) => (e.key === "Enter" || e.key === "F2") && desk.selected.length === 1,
    run(c) {
      const [m] = chosen(c);
      if (m?.editLock) return c.desk.say(LOCKED);
      if (m && !m.slide) c.desk.edit({ id: m.id, start: performance.now() });
    },
  },
  {
    where: "board",
    when: (e, _, c) => e.key in ARROWS && some(c),
    run({ memos }, e) {
      const [x, y] = ARROWS[e.key];
      const step = e.shiftKey ? 40 : 8;
      return memos.nudge(x * step, y * step);
    },
  },
  { where: "board", pass: true, when: (e, _, c) => (e.key === "Delete" || e.key === "Backspace") && some(c), run: ({ desk, memos }) => memos.remove(desk.selected) },
  // 숫자 1~8: 고른 메모의 색(메뉴의 색 순서와 같다).
  { where: "board", when: (e, _, c) => !e.ctrlKey && !e.altKey && !!color(e) && some(c), run: ({ memos }, e) => memos.paint(color(e)) },
];

export function press(e: KeyboardEvent, c: KeyContext) {
  const { past, editing } = c.desk;
  const open = { any: true, today: !past, board: !past && !editing && !typing(e) };
  const command = COMMANDS.find((x) => open[x.where] && x.when(e, e.key.toLowerCase(), c));
  if (!command) return;
  if (!command.pass) e.preventDefault();
  command.run(c, e);
}
