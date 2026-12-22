import { useState, useEffect, useRef } from "react";
import { duration } from "./motion";
import { flushAll } from "./flush";
import { Minus, Square, Copy, X, Pin, Search, Sparkles, Bell, CalendarClock, ListChecks } from "lucide-react";
import { api } from "../ipc";
import type { Day, Group, Memo, Point, Block } from "../model";
import { colors } from "../model";
import { Card } from "../memo/Card";
import icon from "../icon.svg";
import { Archive } from "./Archive";
import { AiPrefs, Band, SplitPanel, useAi } from "./Assist";
import { copyImage, imageOf, textOfMemos } from "./clip";
import { align, type Mode } from "../board/align";
import { Frames } from "./Groups";
import { Shortcuts } from "./Shortcuts";
import { undoStack, reversible, type Step } from "./undo";
import type { Answer, Calendar, Hit } from "../ipc";
import { Settings } from "lucide-react";
function Title({ day, children }: { day: string; children: React.ReactNode }) {
  const [pin, set] = useState(false);
  const [maxed, setMaxed] = useState(false);
  const hover = useRef<number>();
  const max = useRef<HTMLButtonElement>(null),
    drag = useRef<HTMLDivElement>(null);
  useEffect(() => {
    api.control("state").then(set);
    const off = api.on<boolean>("pin_changed", set);
    const update = () => {
      api.maximized().then(setMaxed);
      api.regions(
        [max, drag].map((ref) => {
          const r = ref.current!.getBoundingClientRect();
          return [r.left, r.top, r.right, r.bottom].map((x) =>
            Math.round(x * devicePixelRatio),
          );
        }),
      );
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(drag.current!);
    window.addEventListener("resize", update);
    return () => {
      observer.disconnect();
      off.then((f) => f());
      window.removeEventListener("resize", update);
    };
  }, []);
  return (
    <header>
      <div
        ref={drag}
        className="title"
        onDoubleClick={() => api.control("max")}
        onMouseDown={(e) => {
          if (e.button === 0 && e.detail === 1) api.control("move");
        }}
      >
        <img src={icon} width={24} />
        <b className="ui-title">DeskBoard</b>
        <span className="ui-label">
          {new Date(day + "T12:00").toLocaleDateString("ko-KR", {
            month: "long",
            day: "numeric",
            weekday: "long",
          })}
        </span>
      </div>
      {children}
      <button
        aria-label="상단 고정"
        aria-pressed={pin}
        onClick={() => api.control("pin").then(set)}
      >
        <Pin />
      </button>
      <button aria-label="최소화" onClick={() => api.control("min")}>
        <Minus />
      </button>
      <button
        aria-label={maxed ? "이전 크기로" : "최대화"}
        ref={max}
        onClick={() => {
          clearTimeout(hover.current);
          api.control("max");
        }}
        onPointerEnter={(e) => {
          // Q48: WebView2 takes the hit test, so Windows never sees HTMAXBUTTON on hover.
          if (e.buttons) return;
          hover.current = window.setTimeout(() => api.snap(), 500);
        }}
        onPointerLeave={() => clearTimeout(hover.current)}
      >
        {maxed ? <Copy style={{ transform: "scaleX(-1)" }} /> : <Square />}
      </button>
      <button aria-label="닫기" onClick={() => api.control("close")}>
        <X />
      </button>
    </header>
  );
}
async function load(date?: string) {
  const d = await api.day(date);
  if (d.day !== d.today) return d;
  await sync(d.memos);
  return d;
}
async function sync(memos: Memo[]) {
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

import { snap, snapResize, type Guide } from "../board/snap";
import { pasteKind, sheetCells, sheetWidth } from "../board/paste";
import { Home, Plus, Keyboard } from "lucide-react";
import type { Layout } from "../model";
type Patch = { id: string } & Partial<Layout>;
import { LONG, SHORT } from "../memo/Card";
import { markdown, toggle } from "../memo/render";
import { Schedule, dropTime, titleOf } from "./Schedule";
import { Idle } from "./Idle";
import { nextActions, type Offer } from "../memo/plan";
import { Preferences, useUpdates } from "./Preferences";
import { Morning, freeSlot } from "./Morning";
import { Notices } from "./Notices";
import { planDays } from "./dates";
import type { Prefs } from "../ipc";
/** 왼쪽 달력과 오른쪽 시간표 사이, 메모가 가려지지 않는 판의 빈 영역 (화면 좌표). */
function free() {
  const top = (document.querySelector("header")?.getBoundingClientRect().bottom ?? 48) + 24;
  const a = document.querySelector(".archive")?.getBoundingClientRect();
  const s = document.querySelector(".schedule")?.getBoundingClientRect();
  const left = (a && a.width ? a.right : 0) + 24;
  const right = (s && s.width ? s.left : innerWidth) - 24;
  const bottom = innerHeight - 96;
  return { left, top, right: Math.max(left + 200, right), bottom: Math.max(top + 200, bottom) };
}
/** 메모 하나를 빈 영역 가운데에 놓는 보기 (배율 1). */
function centered(m: { x: number; y: number; w: number; h: number | null }) {
  const f = free();
  return {
    zoom: 1,
    x: (f.left + f.right) / 2 - m.x - m.w / 2,
    y: (f.top + f.bottom) / 2 - m.y - (m.h ?? 172) / 2,
  };
}
/** 홈: 오늘 메모가 모두 빈 영역에 들어오게 (배율은 최대 100%). */
export function fit(memos: { x: number; y: number; w: number; h: number | null; torn: unknown }[]) {
  const f = free();
  const ms = memos.filter((m) => !m.torn);
  if (!ms.length) return { x: f.left, y: f.top, zoom: 1 };
  const x0 = Math.min(...ms.map((m) => m.x)),
    y0 = Math.min(...ms.map((m) => m.y)),
    x1 = Math.max(...ms.map((m) => m.x + m.w)),
    y1 = Math.max(...ms.map((m) => m.y + (m.h ?? 172)));
  const zoom = Math.max(
    0.25,
    Math.min(1, (f.right - f.left) / (x1 - x0), (f.bottom - f.top) / (y1 - y0)),
  );
  return {
    zoom,
    x: f.left + (f.right - f.left - (x1 - x0) * zoom) / 2 - x0 * zoom,
    y: f.top - y0 * zoom + Math.max(0, (f.bottom - f.top - (y1 - y0) * zoom) / 2),
  };
}
export function Board() {
  const updates = useUpdates();
  const [prefs, preferences] = useState<Prefs>();
  useEffect(() => {
    api.prefs().then(preferences);
  }, []);

  const [offer, suggest] = useState<{ id: string; items: Offer[] }>();
  /** FR-70: 글에 든 날짜·시각·목록으로 알림·시간표·체크리스트를 제안한다. 한 번 보인 제안은 다시 묻지 않는다. */
  function propose(m: Memo) {
    const d = latest.current;
    if (!d || d.day !== d.today || prefs?.hints === false || m.editLock || m.kind !== "text") return;
    const items = nextActions(m.md, {
      today: d.today,
      now: new Date(),
      asked: m.asked ?? [],
      open: [prefs?.start ?? 7, prefs?.end ?? 19],
    }).filter((o) => o.kind !== "alarm" || !m.alarm || m.alarm.fired);
    if (!items.length) return;
    patch([{ id: m.id, asked: [...(m.asked ?? []), ...items.map((o) => o.key)] }]);
    suggest({ id: m.id, items });
  }
  async function take(o: Offer) {
    const m = latest.current?.memos.find((x) => x.id === offer?.id);
    if (!m) return;
    suggest((v) => v && { ...v, items: v.items.filter((x) => x !== o) });
    if (o.kind === "alarm") return patch([{ id: m.id, alarm: { at: o.at.toISOString(), fired: false } }]);
    if (o.kind === "slot") {
      const rows = await api.slots(o.day);
      await api.slots(o.day, [
        ...rows,
        { id: crypto.randomUUID(), start: o.start, end: o.end, title: titleOf(m.md), memo: m.id, alert: true },
      ]);
      window.dispatchEvent(new Event("deskboard:slots"));
      return say("시간표에 넣었어요");
    }
    const { BlockNoteEditor } = await import("@blocknote/core");
    const blocks = BlockNoteEditor.create().tryParseMarkdownToBlocks(o.md) as Block[];
    const before = { blocks: m.blocks, md: m.md };
    const saved = await api.save(m, blocks, o.md).catch((e) => (say(String(e)), null));
    if (!saved) return;
    changed(saved);
    history.current.push(
      reversible(
        async () => changed(await api.save(latest.current!.memos.find((x) => x.id === m.id)!, blocks, o.md)),
        async () => changed(await api.save(latest.current!.memos.find((x) => x.id === m.id)!, before.blocks as Block[], before.md)),
      ),
    );
  }
  // ---------- FR-71·72 아침 확인 ----------
  /** 묶음 제안을 받은 뒤 흩어진 메모를 바둑판으로 모은다. 되돌리기는 받기 되돌리기가 판 전체로 한다. */
  async function pack(ids: string[]) {
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    const ms = (latest.current?.memos ?? []).filter((m) => ids.includes(m.id) && !m.editLock && !m.torn && !m.pinned);
    const heights = new Map(Array.from(document.querySelectorAll<HTMLElement>("article[data-id]"), (n) => [n.dataset.id, n.offsetHeight]));
    const next = align(ms.map((m) => ({ id: m.id, x: m.x, y: m.y, w: m.w, h: heights.get(m.id) ?? m.h ?? 172 })), "grid");
    if (next.length) await patch(next);
  }
  /** 오래 남은 할 일 아래에 빈 하위 할 일 둘을 넣고 그 메모를 편집한다. */
  async function splitTodo(memo: string, block: string) {
    const m = latest.current?.memos.find((x) => x.id === memo);
    if (!m || m.editLock) return false;
    const blank = () => ({ id: crypto.randomUUID(), type: "checkListItem", props: { checked: false }, content: [], children: [] });
    let found = false;
    const walk = (bs: Block[]): Block[] =>
      bs.map((b) => {
        const kids = walk((b.children ?? []) as Block[]);
        if (b.id !== block) return { ...b, children: kids } as Block;
        found = true;
        return { ...b, children: [...kids, blank(), blank()] } as Block;
      });
    const blocks = walk(m.blocks ?? []);
    if (!found) return false;
    const { BlockNoteEditor } = await import("@blocknote/core");
    const md = await BlockNoteEditor.create().blocksToMarkdownLossy(blocks as never);
    const before = { blocks: m.blocks, md: m.md };
    const saved = await api.save(m, blocks, md);
    changed(saved);
    history.current.push(
      reversible(
        async () => changed(await api.save(latest.current!.memos.find((x) => x.id === memo)!, blocks, md)),
        async () => changed(await api.save(latest.current!.memos.find((x) => x.id === memo)!, before.blocks as Block[], before.md)),
      ),
    );
    focus(memo);
    edit({ id: memo, start: performance.now() });
    return true;
  }
  /** 오늘(지금 이후), 없으면 다음 일하는 날 시간표의 첫 빈 한 시간에 넣는다. */
  async function scheduleTodo(memo: string, text: string) {
    const today = latest.current!.today;
    // 금·토요일에는 내일(주말)보다 월요일이 다음 일하는 날이다.
    const next = planDays(today).at(-1)!;
    const word = planDays(today).length > 2 ? "월요일" : "내일";
    const now = new Date();
    const local = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, "0")}-${String(now.getDate()).padStart(2, "0")}`;
    const open = [(prefs?.start ?? 7) * 60, (prefs?.end ?? 19) * 60];
    const title = text.length > 40 ? text.slice(0, 40) + "…" : text;
    for (const [d, from, when] of [
      [today, local === today ? now.getHours() * 60 + now.getMinutes() : 24 * 60, "오늘"],
      [next, 0, word],
    ] as const) {
      const rows = await api.slots(d);
      const free = freeSlot(rows, Math.max(from, open[0]), open[1]);
      if (!free) continue;
      const id = crypto.randomUUID();
      await api.slots(d, [...rows, { id, ...free, title, memo, alert: true }]);
      window.dispatchEvent(new Event("deskboard:slots"));
      history.current.push(
        reversible(
          async () => {
            await api.slots(d, [...(await api.slots(d)), { id, ...free, title, memo, alert: true }]);
            window.dispatchEvent(new Event("deskboard:slots"));
          },
          async () => {
            await api.slots(d, (await api.slots(d)).filter((r) => r.id !== id));
            window.dispatchEvent(new Event("deskboard:slots"));
          },
        ),
      );
      say(`${when} ${free.start} 시간표에 넣었어요`);
      return;
    }
    throw Error("오늘과 " + word + " 시간표에 빈 시간이 없어요");
  }
  /** 지난주 돌아보기를 화면 가운데 새 메모로 남긴다. */
  async function weekMemo(md: string) {
    const m = await api.create(point(innerWidth / 2 - 160 * z, innerHeight / 2 - 120 * z), "text", md);
    set((d) => d && { ...d, memos: [...d.memos, m] });
    history.current.push(
      reversible(
        async () => {
          await api.restore(m.id);
          set(await load());
        },
        async () => {
          await api.remove(m.id);
          set((d) => d && { ...d, memos: d.memos.filter((x) => x.id !== m.id) });
        },
      ),
    );
    requestAnimationFrame(() => focus(m.id));
    say("지난주 돌아보기를 메모로 남겼어요");
  }
  function reveal(d: Day, m: Memo) {
    if (!m.group || !d.groups?.some(g => g.id === m.group && g.collapsed)) return;
    d.groups = d.groups.map(g => g.id === m.group ? { ...g, collapsed: false } : g);
    if (d.day === d.today) void api.groups(d.groups);
  }
  function focus(id: string, alarm = false) {
    set((d) => {
      if (!d) return d;
      const m = d.memos.find((m) => m.id === id);
      if (!m || m.torn) return d;
      return { ...d, view: centered(m) };
    });
    requestAnimationFrame(() => {
      const el =
        document.querySelector('[data-id="' + CSS.escape(id) + '"]') ??
        document.querySelector('[data-slot="' + CSS.escape(id) + '"]');
      el?.classList.add("ringing");
      setTimeout(() => el?.classList.remove("ringing"), alarm ? 10000 : 800);
    });
  }

  const [day, set] = useState<Day>();
  const past = !!day && day.day !== day.today;
  const [settings, show] = useState(false);
  // 닫히는 동안(dur-fast) 패널은 흐려지며 클릭을 통과시키고, 끝나면 사라진다(#12).
  const [leaving, fading] = useState(false);
  const away = useRef<number>();
  function configure(on: boolean) {
    clearTimeout(away.current);
    const ms = duration("--dur-fast");
    if (on || !ms) {
      fading(false);
      show(on);
      return;
    }
    fading(true);
    away.current = window.setTimeout(() => {
      fading(false);
      show(false);
    }, ms);
  }
  // 닫기 전에 칸에 남은 설정을 저장한다. 저장이 거절되면 이유가 보이도록 열어 둔다(#3, #4).
  const closeSettings = () => flushAll().then((ok) => ok && configure(false));
  const [cal, calendar] = useState<Calendar>({
    days: [],
    backups: [],
    undo: false,
  });
  // 달력 패널 접힘 상태는 다시 켜도 남는다. 처음에는 창이 좁으면 접는다.
  const [side, setSide] = useState(() => {
    const saved = localStorage.getItem("open:archive");
    return saved ? saved === "1" : innerWidth >= 960;
  });
  const expand = (on: boolean) => {
    localStorage.setItem("open:archive", on ? "1" : "0");
    setSide(on);
  };
  const [all, globalSearch] = useState(false);
  const [query, find] = useState("");
  const [hits, results] = useState<Hit[]>([]);
  /** 오늘 판에 없을 때 알려 줄, 다른 날에서 찾은 메모 수. */
  const [elsewhere, others] = useState(0);
  /** FR-69: 모든 날 찾기에서 "AI에게 묻기"를 눌렀을 때의 답. 검색어가 바뀌면 지운다. */
  const [answer, reply] = useState<(Answer & { q: string; busy?: boolean }) | undefined>();
  async function askAi() {
    const q = query.trim();
    reply({ q, answer: null, busy: true });
    const a = await api.ask(q).catch((e) => ({ answer: null, reason: String(e) }) as Answer);
    reply((v) => (v?.q === q ? { ...a, q } : v));
  }
  const [preparing, prepare] = useState(false);
  const [flash, roll] = useState(false);
  // 하루 넘기기 되살리기 버튼은 오늘 판을 한 번 고치면 숨긴다(#10).
  const [touched, touch] = useState(false);
  const markTouched = () => {
    if (touched || !day) return;
    localStorage.setItem("touched:" + day.today, "1");
    touch(true);
  };
  useEffect(() => {
    if (day) touch(localStorage.getItem("touched:" + day.today) === "1");
  }, [day?.today]);
  const ai = useAi(day?.today);
  const [splitting, splitFor] = useState<string>();
  async function reload() {
    set(await load());
    calendar(await api.calendar());
  }
  function glow(ids: string[]) {
    select(ids);
    setTimeout(() => select([]), 600);
  }
  const search = useRef<HTMLInputElement>(null);
  // 720px 이하에서는 찾기 칸이 머리줄에 들어가지 않는다. 돋보기나 단축키로 머리줄 아래에 펼친다(#6).
  const [finding, showFind] = useState(false);
  const before = useRef<Element | null>(null);
  function openFind() {
    if (!finding) before.current = document.activeElement;
    showFind(true);
    // 펼친 칸이 그려진 뒤에 포커스를 줄 수 있다.
    requestAnimationFrame(() => {
      search.current?.focus();
      search.current?.select();
    });
  }
  function closeFind() {
    if (!finding) return;
    showFind(false);
    const b = before.current as HTMLElement | null;
    before.current = null;
    if (b?.isConnected && b !== document.body) b.focus();
    else (document.activeElement as HTMLElement | null)?.blur();
  }
  const cursor = useRef(0);
  /** 판이 통째로 바뀌면(하루 넘기기, 복원) 전에 하던 일은 되돌릴 수 없다. */
  function forget() {
    history.current = undoStack(redo);
    redo.current = [];
  }
  async function go(date?: string, id?: string) {
    // 되돌리기 기록은 그대로 둔다: 메모를 지우고 지난 판을 보고 와도 Ctrl+Z로 되살린다.
    edit(undefined);
    select([]);
    const d = await load(date);
    const m = d.memos.find((m) => m.id === id);
    if (m) {
      reveal(d, m);
      d.view = centered(m);
      select([m.id]);
    }
    set(d);
  }
  async function action(op: string, date = "", id?: string) {
    await api.archive(op, date, id);
    if (op !== "bring") forget();
    configure(false);
    await go();
    calendar(await api.calendar());
  }
  useEffect(() => {
    const events = [
      api.on("settings", () => configure(true)),
      api.on<Prefs>("preferences", preferences),
      api.on<{ id: string; memo: string | null }>("alarm", (e) =>
        focus(e.memo ?? e.id, true),
      ),
      api.on("day_changed", () => {
        roll(true);
        forget();
        go();
        setTimeout(() => roll(false), 800);
      }),
      api.on<string>("store_error", (msg) => Promise.reject(msg)),
    ];
    function resize() {
      if (innerWidth < 960) setSide(false);
    }
    addEventListener("resize", resize);
    return () => {
      events.forEach((p) => p.then((off) => off()));
      removeEventListener("resize", resize);
    };
  }, []);
  useEffect(() => {
    if (day) api.calendar().then(calendar);
  }, [day?.day, day?.memos.length, settings]);
  useEffect(() => {
    cursor.current = 0;
    others(0);
    if (!query || !day) {
      results([]);
      return;
    }
    // 이 판의 글은 바로 찾고, 슬라이드 속 글과 다른 날은 색인에서 이어 찾는다.
    const here: Hit[] = all
      ? []
      : day.memos
          .filter((m) => m.md?.toLowerCase().includes(query.toLowerCase()))
          .map((m) => ({ day: day.day, id: m.id, text: m.md }));
    if (!all) results(here);
    let live = true;
    // Q45: 색인을 다시 만들 때만 오래 걸린다. 0.3초 넘게 기다리면 "검색 준비 중…"을 보인다.
    const slow = setTimeout(() => live && !here.length && prepare(true), 300);
    api
      .search(query)
      .then((r) => {
        if (!live) return;
        if (all) return results(r);
        const ids = new Set(day.memos.map((m) => m.id));
        const found = new Set(here.map((h) => h.id));
        results([...here, ...r.filter((h) => h.day === day.day && ids.has(h.id) && !found.has(h.id))]);
        others(new Set(r.filter((h) => !ids.has(h.id)).map((h) => h.id)).size);
      })
      .finally(() => {
        clearTimeout(slow);
        if (live) prepare(false);
      });
    return () => {
      live = false;
      clearTimeout(slow);
      prepare(false);
    };
  }, [query, all, day?.memos]);
  const [editing, edit] = useState<{ id: string; start: number }>();
  // 아무것도 안 쓰고 편집을 끝낸 새 메모는 남기지 않는다(#4). 편집기 저장이 끝난 뒤에 본다.
  const latest = useRef(day);
  latest.current = day;
  const wasEditing = useRef<string>();
  useEffect(() => {
    const prev = wasEditing.current;
    wasEditing.current = editing?.id;
    if (!prev || prev === editing?.id) return;
    const t = setTimeout(() => {
      const m = latest.current?.memos.find((m) => m.id === prev);
      if (
        !m ||
        m.kind !== "text" ||
        m.md.replace(/^\s*[-*+] \[[ xX]?\]\s*$/gm, "").trim() ||
        m.editLock || m.pinned ||
        m.torn ||
        m.alarm ||
        latest.current?.day !== latest.current?.today
      )
        return;
      api.remove(prev).then(() =>
        set((d) => d && { ...d, memos: d.memos.filter((o) => o.id !== prev) }),
      );
    }, 400);
    return () => clearTimeout(t);
  }, [editing?.id]);
  const [selected, select] = useState<string[]>([]);
  const [lines, guide] = useState<Guide[]>([]);
  const [box, setBox] = useState<{ x: number; y: number; w: number; h: number } | null>(null);
  const redo = useRef<Step[]>([]);
  const history = useRef<Step[]>(undoStack(redo));
  const nudging = useRef<{ ids: string; at: number; now: Patch[] }>();
  const pointer = useRef({ x: innerWidth / 2, y: innerHeight / 2 });
  const [keys, showKeys] = useState(false);
  /** 잠깐 뜨는 한 줄 안내(복사했어요 등). */
  const [said, setSaid] = useState("");
  const sayTimer = useRef<number>();
  function lockedNotice() {
    say("편집 잠금을 먼저 풀어 주세요");
  }
  function writable(ids: string[]) {
    if (!ids.length) return [];
    const protectedIds = new Set(latest.current?.memos.filter(m => m.editLock).map(m => m.id));
    return ids.filter(id => !protectedIds.has(id));
  }
  function guard(ids: string[]) {
    if (writable(ids).length !== ids.length) throw new Error("편집 잠금을 먼저 풀어 주세요");
  }
  function say(t: string) {
    setSaid(t);
    clearTimeout(sayTimer.current);
    sayTimer.current = window.setTimeout(() => setSaid(""), 1600);
  }
  useEffect(() => {
    if (updates.status?.ready) say("새 버전 " + updates.status.ready + " · 설정에서 설치할 수 있어요");
  }, [updates.status?.ready]);
  /** Space를 누르고 있는 동안은 빈 곳 끌기가 늘 판 이동이다. */
  const space = useRef(false);
  useEffect(() => {
    const typing = (e: KeyboardEvent) =>
      (e.target as Element)?.closest?.("input,textarea,select,[contenteditable=true],.edit");
    function down(e: KeyboardEvent) {
      if (e.code !== "Space" || typing(e)) return;
      e.preventDefault();
      space.current = true;
      document.body.classList.add("panning");
    }
    function up(e: KeyboardEvent) {
      if (e.code !== "Space") return;
      space.current = false;
      document.body.classList.remove("panning");
    }
    const reset = () => {
      space.current = false;
      document.body.classList.remove("panning");
    };
    const auto = (e: MouseEvent) => {
      if (e.button === 1) e.preventDefault();
    };
    addEventListener("keydown", down);
    addEventListener("keyup", up);
    addEventListener("blur", reset);
    addEventListener("mousedown", auto);
    return () => {
      removeEventListener("mousedown", auto);
      removeEventListener("keydown", down);
      removeEventListener("keyup", up);
      removeEventListener("blur", reset);
    };
  }, []);
  const v = day?.view ?? { x: 0, y: 0, zoom: 1 };
  const z = v.zoom;
  function point(x: number, y: number) {
    return { x: (x - v.x) / z, y: (y - v.y) / z };
  }
  /** Ctrl+N·"새 메모" 자리: 화면 가운데. 그 자리에 이미 메모가 있으면 오른쪽 아래로 28px씩 비켜
   *  이어서 쓴 메모가 앞 메모를 통째로 덮지 않게 한다(#11). 더블클릭 자리는 건드리지 않는다. */
  function middle() {
    return clear(point(innerWidth / 2 - 120 * z, innerHeight / 2 - 48 * z), 8);
  }
  /** 같은 자리에 이미 메모가 있으면 오른쪽 아래로 28px씩 비킨 자리. */
  function clear(p: Point, tries = 40) {
    const taken = () =>
      latest.current?.memos.some((m) => !m.torn && Math.abs(m.x - p.x) < 8 && Math.abs(m.y - p.y) < 8);
    for (let i = 0; i < tries && taken(); i++) p = { x: p.x + 28, y: p.y + 28 };
    return p;
  }
  /** 파일들을 메모로 놓는다(끌어 놓기, 탐색기에서 복사해 붙이기). 놓지 못한 것은 알린다. */
  async function files(paths: string[], at: Point) {
    const a = { ...at };
    let bad = 0;
    const ids: string[] = [];
    for (const path of paths) {
      const m = await create(a, "file", path, false, false).catch(() => void bad++);
      if (!m) continue;
      ids.push(m.id);
      a.x += m.w + 24;
    }
    placed(ids);
    if (bad) say(bad === paths.length ? "넣을 수 없어요 · 폴더나 없는 파일이에요" : `${bad}개는 넣지 못했어요 · 폴더나 없는 파일이에요`);
    return paths.length - bad;
  }
  /** 엑셀에서 복사한 칸들을 표가 있는 글 메모로 만든다. */
  async function sheet(at: Point, rows: string[][]) {
    const { BlockNoteEditor } = await import("@blocknote/core");
    const table = { type: "table", content: { type: "tableContent", headerRows: 1, rows: rows.map((cells) => ({ cells })) } };
    const ed = BlockNoteEditor.create({ initialContent: [table] as never });
    const made = await api.create(at, "text", "");
    const m = await api.save(made, ed.document as Block[], ed.blocksToMarkdownLossy());
    const w = sheetWidth(rows);
    await api.layout([{ id: m.id, w }]);
    markTouched();
    set((d) => d && { ...d, memos: [...d.memos, { ...m, w }] });
    placed([m.id]);
    shorten(m.id);
  }
  function view(next: Day["view"], save = true) {
    set((d) => d && { ...d, view: next });
    if (save && !past) api.view(next);
  }
  // 위쪽 띠가 뜰 때 메모 제목을 덮으면 판을 그만큼 내리고, 띠가 사라지면 되돌린다.
  // 그 사이 판을 움직였으면 되돌리지 않는다. 끌거나 쓰는 중에는 건드리지 않는다.
  const bands = useRef<HTMLDivElement>(null);
  const lifted = useRef<{ from: Day["view"]; to: Day["view"] }>();
  const busy = useRef(false);
  busy.current = !!editing;
  useEffect(() => {
    const el = bands.current;
    if (!el) return;
    let down = false;
    const press = (e: Event) => (down = e.type === "pointerdown");
    const names = ["pointerdown", "pointerup", "pointercancel"];
    names.forEach((n) => addEventListener(n, press, true));
    const seen = new ResizeObserver(() => {
      const d = latest.current;
      if (!d || down || busy.current || el.querySelector(".band-list")) return;
      const r = el.getBoundingClientRect();
      const { x, y, zoom } = d.view;
      if (!r.height) {
        const l = lifted.current;
        lifted.current = undefined;
        if (l && l.to.x === x && l.to.y === y && l.to.zoom === zoom) view(l.from);
        return;
      }
      const tops = d.memos
        .filter((m) => !m.torn && x + m.x * zoom < r.right && x + (m.x + m.w) * zoom > r.left)
        .map((m) => y + m.y * zoom)
        .filter((top) => top >= r.top - 24 && top < r.bottom + 12);
      if (!tops.length) return;
      const to = { x, y: y + r.bottom + 12 - Math.min(...tops), zoom };
      lifted.current = { from: lifted.current?.from ?? d.view, to };
      view(to);
    });
    seen.observe(el);
    return () => {
      seen.disconnect();
      names.forEach((n) => removeEventListener(n, press, true));
    };
  }, [!day, past, !!splitting]);
  function zoom(n: number, x = innerWidth / 2, y = innerHeight / 2) {
    n = Math.min(2, Math.max(0.25, n));
    const at = point(x, y);
    view({ x: x - at.x * n, y: y - at.y * n, zoom: n });
  }
  /** 글이 바뀌었을 때: 글만 바꿔 넣는다. 편집기는 편집을 시작할 때의 메모를 들고 있어서,
   *  자리·크기까지 덮으면 편집 중에 늘린 폭이 저장 때마다 옛 폭으로 돌아갔다가 다시 늘어난다. */
  function changed(m: Memo) {
    markTouched();
    propose(m);
    const { blocks, md, md_changed, edited, kind, url, file, locked, lockedBy } = m;
    set(
      (d) =>
        d && {
          ...d,
          memos: d.memos.map((o) =>
            o.id === m.id ? { ...o, blocks, md, md_changed, edited, kind, url, file, locked, lockedBy } : o,
          ),
        },
    );
  }
  async function create(at: Point, kind = "text", payload?: unknown, todo = false, record = true) {
    if (past) throw Error();
    markTouched();
    const start = performance.now();
    let m = await api.create(at, kind, payload);
    if (todo) {
      const blocks = [{ type: "checkListItem", props: { checked: false }, content: [], children: [] }] as Block[];
      m = await api.save(m, blocks, "- [ ] ");
    }
    set((d) => d && { ...d, memos: [...d.memos, m] });
    if (record) placed([m.id]);
    if (payload && kind === "text") {
      propose(m);
      shorten(m.id);
    }
    if (payload === undefined) edit({ id: m.id, start });
    return m;
  }
  /** 붙인 글이 아주 길면 메모 높이를 멈추고 안에서 스크롤한다. */
  function shorten(id: string) {
    requestAnimationFrame(() =>
      requestAnimationFrame(() => {
        const el = document.querySelector<HTMLElement>('article[data-id="' + CSS.escape(id) + '"]');
        if (el && el.offsetHeight > LONG) void patch([{ id, h: SHORT }]);
      }),
    );
  }
  async function patch(changes: Patch[]) {
    if (!past) markTouched();
    await api.layout(changes);
    const byId = new Map(changes.map((c) => [c.id, c]));
    set(
      (d) =>
        d && {
          ...d,
          memos: d.memos.map((m) =>
            byId.has(m.id) ? { ...m, ...byId.get(m.id) } : m,
          ),
        },
    );
  }
  // 묶음: 판의 groups(이름·색)와 메모의 group 값.
  async function saveGroups(groups: Group[]) {
    await api.groups(groups);
    set((d) => d && { ...d, groups });
  }
  /** 고른 메모를 새 묶음으로 묶는다. 다른 묶음에서 빠져 비게 된 묶음은 없앤다. */
  async function group(ids: string[]) {
    ids = writable(ids);
    if (past || ids.length < 2) return;
    const before = day!.groups ?? [];
    const old = day!.memos.filter((m) => ids.includes(m.id)).map((m) => ({ id: m.id, group: m.group ?? null }));
    const id = "g_" + Date.now().toString(36) + Math.random().toString(36).slice(2, 8);
    const left = day!.memos.filter((m) => !ids.includes(m.id) && m.group).map((m) => m.group);
    const after = [
      ...before.filter((g) => left.includes(g.id)),
      { id, title: "묶음", color: "blue" as const },
    ];
    const doIt = async () => {
      guard(ids);
      await saveGroups(after);
      await patch(ids.map((i) => ({ id: i, group: id })));
    };
    await doIt();
    history.current.push(
      reversible(doIt, async () => {
        await patch(old);
        await saveGroups(before);
      }),
    );
    say("묶었어요 · 이름표를 두 번 누르면 이름을 바꿔요");
  }
  /** 묶음을 푼다(메모는 그대로). */
  async function ungroup(gid: string) {
    const before = day!.groups ?? [];
    const members = day!.memos.filter((m) => m.group === gid).map((m) => m.id);
    if (writable(members).length !== members.length) return lockedNotice();
    const doIt = async () => {
      await patch(members.map((i) => ({ id: i, group: null })));
      await saveGroups(before.filter((g) => g.id !== gid));
    };
    await doIt();
    history.current.push(
      reversible(doIt, async () => {
        guard(members);
        await saveGroups(before);
        await patch(members.map((i) => ({ id: i, group: gid })));
      }),
    );
  }
  async function leave(id: string) {
    const m = day!.memos.find((x) => x.id === id);
    if (!m?.group) return;
    const gid = m.group;
    const rest = day!.memos.filter((x) => x.group === gid && x.id !== id);
    // 하나만 남으면 묶음 자체를 푼다.
    if (rest.length < 2) return ungroup(gid);
    await patch([{ id, group: null }]);
    history.current.push(
      reversible(
        () => patch([{ id, group: null }]),
        () => patch([{ id, group: gid }]),
      ),
    );
  }
  async function renameGroup(gid: string, title: string) {
    await saveGroups((day!.groups ?? []).map((g) => (g.id === gid ? { ...g, title } : g)));
  }
  async function gone(ids: string[]) {
    guard(ids);
    // 그 사이 따로 지운 메모는 건너뛴다.
    const here = ids.filter((id) => latest.current?.memos.some((m) => m.id === id));
    for (const id of here) await api.remove(id);
    set((d) => d && { ...d, memos: d.memos.filter((m) => !here.includes(m.id)) });
  }
  async function revive(ids: string[]) {
    for (const id of ids) await api.restore(id);
    set(await load());
  }
  /** 새로 놓은 메모들(새 메모, 붙여넣기, 파일)을 되돌리기 한 번으로 뺄 수 있게 한다. */
  function placed(ids: string[]) {
    if (!ids.length) return;
    history.current.push(
      reversible(
        () => revive(ids),
        async () => {
          await gone(ids);
          say("방금 넣은 메모를 뺐어요 · Ctrl+Y로 되살려요");
        },
      ),
    );
  }
  /** 체크박스를 누른 것도 되돌린다. 그 사이 글을 고쳤어도 그 줄만 다시 바꾼다. */
  function checked(memo: string, block: string) {
    const flip = async () => {
      const m = latest.current?.memos.find((x) => x.id === memo);
      if (!m?.blocks) return;
      guard([memo]);
      const b = toggle(m.blocks, block);
      changed(await api.save(m, b, markdown(b, m.md)));
    };
    history.current.push(reversible(flip, flip));
  }
  async function remove(ids: string[]) {
    ids = writable(ids);
    if (!ids.length) return lockedNotice();
    await gone(ids);
    history.current.push(reversible(() => gone(ids), () => revive(ids)));
    select([]);
  }
  async function duplicate(ids: string[]) {
    const made: Memo[] = [];
    for (const m of day!.memos.filter((m) => ids.includes(m.id))) {
      if (m.kind === "image" || !m.blocks) continue;
      const at = { x: m.x + 24, y: m.y + 24 };
      const payload =
        m.kind === "file" ? m.file?.path : m.kind === "link" ? m.url : "";
      let c = await api.create(at, m.kind, payload, m.id);
      if (m.kind === "text") c = await api.save(c, m.blocks, m.md);
      const look = { id: c.id, color: m.color, w: m.w, h: m.h };
      await api.layout([look]);
      made.push({ ...c, ...look });
    }
    if (!made.length) return;
    const ids2 = made.map((m) => m.id);
    set((d) => d && { ...d, memos: [...d.memos, ...made] });
    select(ids2);
    history.current.push(
      reversible(
        async () => {
          for (const id of ids2) await api.restore(id);
          set(await load());
        },
        async () => {
          guard(ids2);
          for (const id of ids2) await api.remove(id);
          set(
            (d) =>
              d && {
                ...d,
                memos: d.memos.filter((m) => !ids2.includes(m.id)),
              },
          );
        },
      ),
    );
  }
  async function arrange(mode: Mode) {
    const ms = day!.memos.filter(m => selected.includes(m.id) && !m.editLock && !m.torn);
    const heights = new Map(Array.from(document.querySelectorAll<HTMLElement>("article[data-id]"),
      n => [n.dataset.id, n.offsetHeight]));
    const next = align(ms.map(m => ({
      id: m.id, x:m.x, y:m.y, w:m.w, h: heights.get(m.id) ?? m.h ?? 172,
    })), mode);
    if (!next.length) return;
    const old = ms.map(({id,x,y,w,h}) => ({id,x,y,w,h}));
    await patch(next);
    history.current.push(reversible(() => patch(next), () => patch(old)));
  }
  async function nudge(dx: number, dy: number) {
    const ms = day!.memos.filter((m) => selected.includes(m.id) && !m.torn && !m.editLock);
    if (!ms.length) return;
    const key = ms.map((m) => m.id).join();
    const now = ms.map((m) => ({ id: m.id, x: m.x + dx, y: m.y + dy }));
    await patch(now);
    const last = nudging.current;
    if (last && last.ids === key && performance.now() - last.at < 800) {
      last.at = performance.now();
      last.now = now;
      return;
    }
    const old = ms.map(({ id, x, y }) => ({ id, x, y }));
    const n = { ids: key, at: performance.now(), now };
    nudging.current = n;
    history.current.push(
      reversible(
        () => patch(n.now),
        () => patch(old),
      ),
    );
  }
  useEffect(() => {
    load().then(set);
    const p = api.on<Memo>("memo_changed", (m) =>
      set((d) =>
        d && d.day === d.today
          ? { ...d, memos: d.memos.map((o) => (o.id === m.id ? m : o)) }
          : d,
      ),
    );
    function outside(e: PointerEvent) {
      // 설정이 열려 있으면 판이나 다른 곳을 누를 때 닫는다.
      if (!(e.target as Element).closest(".settings,[aria-label=설정]")) closeSettings();
      if (
        !(e.target as Element).closest(
          ".edit,.bn-container,[data-portal],.mantine-Popover-dropdown",
        )
      )
        edit(undefined);
    }
    const resize = () => set((d) => d && { ...d });
    addEventListener("resize", resize);
    addEventListener("pointerdown", outside, true);
    return () => {
      p.then((off) => off());
      removeEventListener("resize", resize);
      removeEventListener("pointerdown", outside, true);
    };
  }, []);
  useEffect(() => {
    const p = api.drop(async (paths, at) => {
      if (past) return;
      await files(paths, point(at.x, at.y));
    });
    return () => {
      p.then((off) => off());
    };
  }, [v, past]);
  useEffect(() => {
    function key(e: KeyboardEvent) {
      if (e.ctrlKey && e.key.toLowerCase() === "f") {
        e.preventDefault();
        globalSearch(e.shiftKey);
        if (e.shiftKey) expand(true);
        else if (past) go();
        openFind();
        return;
      }
      if (e.ctrlKey && (e.key === "/" || e.code === "Slash")) {
        e.preventDefault();
        showKeys((o) => !o);
        return;
      }
      if (e.key === "Escape") {
        showKeys(false);
        if (!editing && !query) select([]);
        edit(undefined);
        closeSettings();
        find("");
        globalSearch(false);
        closeFind();
        if (document.activeElement === search.current) search.current?.blur();
      }
      if (past) return;
      if (e.ctrlKey && e.key.toLowerCase() === "n") {
        e.preventDefault();
        // Ctrl+Shift+N: 체크박스 한 줄로 시작하는 할 일 메모.
        create(
          middle(),
          "text",
          undefined,
          e.shiftKey,
        );
      }
      if (e.ctrlKey && (e.key === "0" || e.key === "=" || e.key === "+" || e.key === "-")) {
        e.preventDefault();
        if (e.key === "0") view(fit(day!.memos));
        else zoom(z + (e.key === "-" ? -0.1 : 0.1));
        return;
      }
      if (editing || (e.target as Element)?.closest?.("input,textarea")) return;
      const k = e.key.toLowerCase();
      if (e.ctrlKey && k === "z" && !e.shiftKey) {
        e.preventDefault();
        const step = history.current.pop();
        if (step) step().then((back) => back && redo.current.push(back)).catch((err) => {
          Array.prototype.push.call(history.current, step);
          say(String(err));
        });
        return;
      }
      if (e.ctrlKey && (k === "y" || (k === "z" && e.shiftKey))) {
        e.preventDefault();
        const step = redo.current.pop();
        if (step) step().then((back) => back && Array.prototype.push.call(history.current, back)).catch((err) => {
          redo.current.push(step);
          say(String(err));
        });
        return;
      }
      // Ctrl+C: 슬라이드 메모 하나면 슬라이드(+그림), 이미지 메모 하나면 이미지, 아니면 고른 메모의 글.
      if (e.ctrlKey && k === "c" && selected.length && !getSelection()?.toString()) {
        e.preventDefault();
        const ms = day!.memos.filter((m) => selected.includes(m.id));
        if (ms.length === 1 && ms[0].slide) {
          api.copySlide(ms[0].id, past ? day!.day : undefined).then(
            () => say("슬라이드를 복사했어요 · PowerPoint에 붙여 넣으면 편집할 수 있어요"),
            (e) => say(String(e)),
          );
          return;
        }
        const url = ms.length === 1 ? imageOf(ms[0]) : undefined;
        (url
          ? api.imageBlob(ms[0].id, url, past ? day!.day : undefined).then(copyImage)
          : navigator.clipboard.writeText(textOfMemos(ms))
        ).then(
          () => say(url ? "이미지를 복사했어요" : "글을 복사했어요"),
          () => say("복사하지 못했어요"),
        );
        return;
      }
      if (e.ctrlKey && k === "a") {
        e.preventDefault();
        select(day!.memos.filter((m) => !m.torn && !(m.group && folded.has(m.group))).map((m) => m.id));
        return;
      }
      if (e.ctrlKey && k === "g") {
        e.preventDefault();
        if (e.shiftKey) {
          const gids = new Set(
            day!.memos.filter((m) => selected.includes(m.id) && m.group).map((m) => m.group!),
          );
          gids.forEach((g) => void ungroup(g));
        } else group(selected);
        return;
      }
      if (e.ctrlKey && k === "d") {
        e.preventDefault();
        if (selected.length) duplicate(selected);
        return;
      }
      if ((e.key === "Enter" || e.key === "F2") && selected.length === 1) {
        e.preventDefault();
        if (!writable(selected).length) return lockedNotice();
        if (day!.memos.find((m) => m.id === selected[0])?.slide) return;
        edit({ id: selected[0], start: performance.now() });
        return;
      }
      const arrows: Record<string, [number, number]> = {
        ArrowLeft: [-1, 0],
        ArrowRight: [1, 0],
        ArrowUp: [0, -1],
        ArrowDown: [0, 1],
      };
      if (arrows[e.key] && selected.length) {
        e.preventDefault();
        const step = e.shiftKey ? 40 : 8;
        nudge(arrows[e.key][0] * step, arrows[e.key][1] * step);
        return;
      }
      if ((e.key === "Delete" || e.key === "Backspace") && selected.length)
        remove(selected);
      // 숫자 1~8: 고른 메모의 색(메뉴의 색 순서와 같다).
      const n = Number(e.key);
      if (!e.ctrlKey && !e.altKey && n >= 1 && n <= colors.length && selected.length) {
        e.preventDefault();
        const color = colors[n - 1];
        const old = day!.memos
          .filter((m) => selected.includes(m.id) && !m.editLock)
          .map((m) => ({ id: m.id, color: m.color }));
        if (!old.length) return lockedNotice();
        const next = old.map((o) => ({ id: o.id, color }));
        patch(next).then(() =>
          history.current.push(
            reversible(
              () => patch(next),
              () => patch(old),
            ),
          ),
        );
      }
    }
    async function paste(e: ClipboardEvent) {
      if (editing || (e.target as Element)?.closest?.("input,textarea")) return;
      if (past) return;
      const data = e.clipboardData;
      if (!data) return;
      const image = Array.from(data.files).find((f) =>
        f.type.startsWith("image/"),
      );
      const t = data.getData("text/plain");
      const cells = sheetCells(data.getData("text/html"), t);
      const some = data.files.length > 0;
      e.preventDefault();
      // 마우스를 움직이지 않고 이어 붙이면 앞 메모를 덮지 않게 비켜 놓는다.
      const a = clear(point(pointer.current.x, pointer.current.y));
      // FR-73: PowerPoint 슬라이드면 원본까지 보관한다. 클립보드는 이 붙여넣기 때만 읽는다.
      try {
        const slide = await api.pasteSlide(a);
        if (slide) {
          markTouched();
          set((d) => d && { ...d, memos: [...d.memos, slide] });
          select([slide.id]);
          placed([slide.id]);
          say(`PowerPoint 슬라이드 ${slide.slides ?? 1}장을 보관했어요`);
          return;
        }
      } catch {
        // 클립보드를 못 열어 슬라이드인지 모를 때도 브라우저가 준 글·이미지는 그대로 붙인다.
      }
      if (cells) {
        // 엑셀은 칸을 그림으로도 함께 준다. 고치고 찾을 수 있게 표나 글로 붙인다.
        if (cells.length > 1 || cells[0].length > 1) return sheet(a, cells);
        await create(a, pasteKind(cells[0][0]), cells[0][0]);
        return;
      }
      if (some && !t) {
        const paths = await api.clipboardFiles().catch(() => []);
        if (paths.length && ((await files(paths, a)) || !image)) return;
      }
      if (image) {
        markTouched();
        const m = await api.createImage(a, image);
        set((d) => d && { ...d, memos: [...d.memos, m] });
        placed([m.id]);
        return;
      }
      if (!t) return void (some && say("붙일 수 없는 파일이에요 · 파일로 저장한 뒤 넣어 주세요"));
      await create(a, pasteKind(t), t);
    }
    function wheel(e: WheelEvent) {
      if (
        !(e.target as Element).closest("main") ||
        (e.target as Element).closest(".edit, aside")
      )
        return;
      // 메모 안에서 그 방향으로 더 스크롤할 수 있으면(긴 글, 가로로 긴 코드) 판 대신 그 안을 스크롤한다.
      // 가로 휠(MX Master 엄지 휠)과 Shift+휠은 가로 방향이다.
      if (!e.ctrlKey) {
        const across = e.shiftKey || Math.abs(e.deltaX) > Math.abs(e.deltaY);
        const d = across ? e.deltaX || e.deltaY : e.deltaY;
        for (
          let el = e.target as HTMLElement | null;
          el && el.tagName !== "MAIN";
          el = el.parentElement
        ) {
          const style = getComputedStyle(el);
          const can = across
            ? /auto|scroll/.test(style.overflowX) && el.scrollWidth > el.clientWidth
            : /auto|scroll/.test(style.overflowY) && el.scrollHeight > el.clientHeight;
          if (!can) continue;
          // 스크롤할 수 있는 메모 위에서는 끝까지 가도 판으로 넘기지 않는다(판은 메모 밖에서 움직인다).
          if (across && e.shiftKey && !e.deltaX) {
            // Shift+휠은 브라우저가 가로로 바꿔 주지 않을 수 있어 직접 옮긴다.
            e.preventDefault();
            el.scrollLeft += d;
          }
          return;
        }
      }
      e.preventDefault();
      if (e.ctrlKey)
        zoom(z * Math.exp(-e.deltaY * 0.002), e.clientX, e.clientY);
      else view({ ...v, x: v.x - e.deltaX, y: v.y - e.deltaY });
    }
    /** 쓰고 있는 메모에 파일을 붙이면 그 메모 옆에 파일 메모로 놓는다. */
    async function beside(e: Event) {
      const m = day!.memos.find((m) => m.id === (e as CustomEvent<string>).detail);
      if (!m || past) return;
      e.preventDefault();
      const paths = await api.clipboardFiles().catch(() => []);
      if (paths.length) await files(paths, clear({ x: m.x + m.w + 24, y: m.y }));
      else say("붙일 수 없는 파일이에요 · 파일로 저장한 뒤 넣어 주세요");
    }
    addEventListener("deskboard:files", beside);
    addEventListener("keydown", key);
    addEventListener("paste", paste);
    addEventListener("wheel", wheel, { passive: false });
    return () => {
      removeEventListener("deskboard:files", beside);
      removeEventListener("keydown", key);
      removeEventListener("paste", paste);
      removeEventListener("wheel", wheel);
    };
  });
  const pending = useRef(new Set<string>());
  const edges = new Set<string>();
  const folded = new Set(day?.groups?.filter(g => g.collapsed).map(g => g.id));
  const nearby = (day?.memos ?? []).filter((m) => {
    if ((m.torn && !past) || (m.group && folded.has(m.group))) return false;
    const x = m.x * z + v.x,
      y = m.y * z + v.y,
      w = m.w * z,
      h = (m.h ?? 172) * z;
    if (x + w < 0) edges.add("left");
    if (x > innerWidth) edges.add("right");
    if (y + h < 48) edges.add("top");
    if (y > innerHeight) edges.add("bottom");
    return (
      m.id === editing?.id ||
      (x + w >= -innerWidth &&
        x <= innerWidth * 2 &&
        y + h >= -innerHeight &&
        y <= innerHeight * 2)
    );
  });
  useEffect(() => {
    if (!day) return;
    const ids = nearby
      .filter((m) => !m.blocks && !pending.current.has(m.id))
      .map((m) => m.id);
    if (!ids.length) return;
    ids.forEach((id) => pending.current.add(id));
    api
      .bodies(day.day, ids)
      .then(async (rows) => {
        if (day.day === day.today) await sync(rows);
        const map = new Map(rows.map((m) => [m.id, m]));
        set((d) =>
          d?.day === day.day
            ? {
                ...d,
                memos: d.memos.map((m) =>
                  !m.blocks && map.has(m.id) ? { ...map.get(m.id)!, ...m } : m,
                ),
              }
            : d,
        );
      })
      .finally(() => ids.forEach((id) => pending.current.delete(id)));
  });
  if (!day) return null;
  const selectionCount = writable(selected).length;
  const visible = nearby.filter((m) => m.blocks);
  /** 누른 메모를 맨 앞으로(back이면 맨 뒤로). 내용을 고친 게 아니라 하루 넘기기 되돌리기 버튼은 그대로 둔다. */
  function order(ids: string[], back = false) {
    if (past || !ids.length || ids.some(id => day!.memos.find(m => m.id === id)?.editLock)) return;
    const rest = day!.memos.filter((m) => !ids.includes(m.id)).sort((a, b) => a.z - b.z);
    const mine = day!.memos.filter((m) => ids.includes(m.id)).sort((a, b) => a.z - b.z);
    const top = rest.reduce((n, m) => Math.max(n, m.z), 0);
    if (!back && mine.every((m) => m.z > top)) return;
    const seq = back ? [...mine, ...rest] : [...rest, ...mine];
    const changes = rest.some(m => m.editLock)
      ? mine.map((m, i) => ({ id: m.id, z: back
          ? rest.reduce((v, o) => Math.min(v, o.z), 0) - mine.length + i : top + 1 + i }))
      : seq
      .map((m, i) => ({ id: m.id, z: i + 1 }))
      .filter((c) => day!.memos.find((m) => m.id === c.id)!.z !== c.z);
    api.layout(changes).catch(() => {});
    const byId = new Map(changes.map((c) => [c.id, c.z]));
    set(
      (d) =>
        d && {
          ...d,
          memos: d.memos.map((m) => (byId.has(m.id) ? { ...m, z: byId.get(m.id)! } : m)),
        },
    );
  }
  function down(e: React.PointerEvent<HTMLElement>) {
    const target = e.target as Element;
    // 가운데 버튼은 어디서 눌러도 판을 옮긴다.
    const middle = e.button === 1;
    if (
      (e.button && !middle) ||
      (!middle && !target.closest(".grip") && target.closest("a,button,label,.edit,form,.menu"))
    )
      return;
    if (middle) e.preventDefault();
    const el = middle ? null : target.closest("article");
    // 묶음 틀의 바탕이나 이름표를 끌면 묶음 전체가 움직인다.
    const frame =
      middle || el || past || target.closest("input,button")
        ? null
        : (target.closest(".group-frame") as HTMLElement | null);
    const crew = frame
      ? day!.memos.filter((a) => !a.torn && a.group === frame.dataset.group)
      : [];
    const m = frame
      ? [...crew].sort((a, b) => a.y - b.y || a.x - b.x)[0]
      : visible.find((m) => m.id === el?.dataset.id);
    if (past && m) return;
    const x = e.clientX,
      y = e.clientY,
      root = e.currentTarget;
    // 빈 곳 끌기: 설정이 "판 이동"이면 Shift로 상자 선택, "상자 선택"이면 Space·가운데 버튼으로 판 이동.
    // 빈 곳 끌기: "판 이동"이면 Ctrl+끌기로 상자 선택, "상자 선택"이면 그냥 끌기가 상자(Space·가운데 버튼은 판 이동).
    const boxing =
      !m && !middle && (prefs?.drag === "select" ? !space.current : e.ctrlKey);
    if (boxing) {
      // Shift+빈 곳 끌기: 상자에 걸친 메모를 고른다(Ctrl도 누르면 지금 고른 것에 더한다).
      // Shift를 같이 누르면 지금 고른 것에 더한다.
      const keep = e.shiftKey ? selected : [];
      const nodes = Array.from(root.querySelectorAll<HTMLElement>("main article[data-id]"));
      const pick = (p: PointerEvent | React.PointerEvent) => {
        const r = {
          x: Math.min(x, p.clientX),
          y: Math.min(y, p.clientY),
          w: Math.abs(p.clientX - x),
          h: Math.abs(p.clientY - y),
        };
        setBox(r);
        const hit = nodes
          .filter((n) => {
            const b = n.getBoundingClientRect();
            return b.left < r.x + r.w && b.right > r.x && b.top < r.y + r.h && b.bottom > r.y;
          })
          .map((n) => n.dataset.id!);
        select([...new Set([...keep, ...hit])]);
      };
      const move = (p: PointerEvent) => pick(p);
      const up = () => {
        removeEventListener("pointermove", move);
        setBox(null);
      };
      addEventListener("pointermove", move);
      addEventListener("pointerup", up, { once: true });
      addEventListener("pointercancel", up, { once: true });
      return;
    }
    if (m && e.ctrlKey) {
      select(
        selected.includes(m.id)
          ? selected.filter((i) => i !== m.id)
          : [...selected, m.id],
      );
      return;
    }
    if (frame && day!.memos.some(a => a.group === frame.dataset.group && a.editLock)) return lockedNotice();
    if (m?.editLock) {
      select(e.shiftKey ? selected.includes(m.id) ? selected.filter(id => id !== m.id) : [...selected, m.id] : [m.id]);
      return lockedNotice();
    }
    const edge = (target.closest(".grip") as HTMLElement | null)?.dataset.edge ?? "";
    const size = !!edge;
    const ids = frame
      ? crew.map((a) => a.id)
      : m
        ? // 고른 메모가 여럿이면 옮기기도, 가장자리로 크기 바꾸기도 모두 같이 한다.
          selected.includes(m.id)
          ? writable(selected)
          : [m.id]
        : [];
    // Shift+누르기: 끌지 않고 떼면 선택에 넣고 빼기, 끌면 가로·세로 한 방향으로만 옮긴다.
    const before = selected;
    const shiftDown = e.shiftKey && !!m && !frame;
    select(ids);
    order(ids);
    const active = day!.memos.filter((a) => ids.includes(a.id));
    const rects = new Map(
      Array.from(root.querySelectorAll("article")).map((a) => [
        a.dataset.id,
        a,
      ]),
    );
    const height = (a: Memo) => rects.get(a.id)?.offsetHeight ?? a.h ?? 172;
    const others = visible
      .filter((a) => !ids.includes(a.id))
      .map((a) => ({ x: a.x, y: a.y, w: a.w, h: height(a) }));
    const h = m ? height(m) : 0;
    // 끄는 동안 DOM 높이가 바뀌므로 시작할 때 한 번만 잰다.
    const heights = new Map(active.map((a) => [a.id, height(a)]));
    const offset = m
      ? { x: point(x, y).x - m.x, y: point(x, y).y - m.y }
      : { x: 0, y: 0 };
    let preview = false,
      out = false,
      moved = false,
      changes: Patch[] = [],
      next = v;
    const capture = el ?? root;
    if (e.isTrusted) capture.setPointerCapture(e.pointerId);
    function move(p: PointerEvent) {
      const dx = (p.clientX - x) / z,
        dy = (p.clientY - y) / z;
      if (!moved && Math.hypot(dx, dy) * z < 4) return;
      moved = true;
      if (m && !frame && !size) dropTime(p.clientX, p.clientY);
      if (!m) {
        next = { ...v, x: v.x + dx * z, y: v.y + dy * z };
        view(next, false);
        return;
      }
      const outside =
        p.clientX < 0 ||
        p.clientX > innerWidth ||
        p.clientY < 0 ||
        p.clientY > innerHeight;
      if (!size && !frame && ids.length === 1 && outside) {
        if (m.file && target.closest(".memo-body")) {
          stop();
          api.dragFile(m.id).then((r) => {
            if (
              r.result.toLowerCase() === "cancel" ||
              r.result.toLowerCase() === "canceled"
            )
              api.drag(m.id, "out", p.clientX, p.clientY, offset.x, offset.y);
          });
          return;
        }
        preview = out = true;
        api.drag(m.id, "preview", p.clientX, p.clientY, offset.x, offset.y);
        return;
      }
      if (out) {
        api.drag(m.id, "hide");
        out = false;
      }
      // Shift를 누르는 동안은 많이 움직인 쪽(가로 또는 세로) 한 방향으로만 옮긴다.
      const lock = !size && p.shiftKey ? (Math.abs(dx) >= Math.abs(dy) ? "x" : "y") : "";
      const r = snap(
        { x: m.x + (lock === "y" ? 0 : dx), y: m.y + (lock === "x" ? 0 : dy), w: m.w, h },
        others,
        z,
        p.altKey,
      );
      if (lock === "x") r.y = m.y;
      if (lock === "y") r.x = m.x;
      // 고정한 축의 가이드선은 지운다(세로로만 움직이면 가로 맞춤선만 남긴다).
      const guides = lock ? r.guides.filter((g) => g.axis === lock) : r.guides;
      // 크기: 끄는 메모를 다른 메모의 가장자리·크기에 붙이고, 붙은 만큼을 고른 메모 모두에 쓴다.
      let sx = dx,
        sy = dy,
        lead: { w: number; h: number } | undefined;
      if (size) {
        const raw = { x: m.x, y: m.y, w: m.w, h };
        if (edge.includes("e")) raw.w = m.w + dx;
        if (edge.includes("w")) raw.x = m.x + dx, raw.w = m.w - dx;
        if (edge.includes("s")) raw.h = h + dy;
        if (edge.includes("n")) raw.y = m.y + dy, raw.h = h - dy;
        const s = snapResize(raw, edge, others, z, p.altKey);
        sx = edge.includes("w") ? m.w - s.w : s.w - m.w;
        sy = edge.includes("n") ? h - s.h : s.h - h;
        lead = s;
        guide(s.guides);
      } else guide(guides);
      changes = active.map((a) => {
        const node = rects.get(a.id);
        const width = (w: number) => Math.min(1600, Math.max(160, w));
        const delta: { x?: number; y?: number; w?: number; h?: number } = {};
        if (!size) {
          delta.x = a.x + r.x - m.x;
          delta.y = a.y + r.y - m.y;
        }
        // 크기는 끄는 만큼 메모마다 자기 크기에서 같이 늘이고 줄인다.
        // 같이 고른 메모가 끄는 메모와 거의 같은 크기가 되면 똑같은 크기로 붙인다.
        const ah = heights.get(a.id) ?? h;
        const near = (v: number, to?: number) =>
          to != null && a.id !== m.id && Math.abs(v - to) < 8 / z ? to : v;
        if (edge.includes("e")) delta.w = width(near(a.w + sx, lead?.w));
        if (edge.includes("w")) {
          delta.w = width(near(a.w - sx, lead?.w));
          delta.x = a.x + a.w - delta.w;
        }
        const tall = (v: number) => Math.max(64, Math.min(2400, v));
        if (edge.includes("s")) delta.h = tall(near(ah + sy, lead?.h));
        if (edge.includes("n")) {
          delta.h = tall(near(ah - sy, lead?.h));
          delta.y = a.y + ah - delta.h;
        }
        if (node) {
          node.classList.add("moving");
          if (size) {
            if (delta.w != null) node.style.width = delta.w + "px";
            if (delta.h != null) node.style.height = delta.h + "px";
            if (delta.x != null) node.style.left = delta.x + "px";
            if (delta.y != null) node.style.top = delta.y + "px";
          } else
            node.style.transform =
              "translate(" + (r.x - m.x) + "px," + (r.y - m.y) + "px)";
        }
        return { id: a.id, ...delta };
      });
      if (frame)
        frame.style.transform = "translate(" + (r.x - m.x) + "px," + (r.y - m.y) + "px)";
    }
    function stop() {
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", end);
      removeEventListener("pointercancel", cancel);
      guide([]);
      if (frame) frame.style.transform = "";
      for (const a of active) {
        const n = rects.get(a.id);
        if (n) {
          n.classList.remove("moving");
          n.style.transform = "";
          n.style.left = a.x + "px";
          n.style.top = a.y + "px";
          n.style.width = a.w + "px";
          n.style.height = a.h ? a.h + "px" : "";
        }
      }
    }
    function cancel() {
      stop();
      if (m && preview) api.drag(m.id, "cancel");
      if (!m) view(v, false);
    }
    async function end(p: PointerEvent) {
      if (!moved) {
        stop();
        if (shiftDown && m)
          select(
            before.includes(m.id) ? before.filter((i) => i !== m.id) : [...before, m.id],
          );
        return;
      }
      if (!m) {
        stop();
        view(next);
        return;
      }
      if (!frame && !size && dropTime(p.clientX, p.clientY, m)) {
        if (preview) api.drag(m.id, "cancel");
        stop();
        return;
      }
      if (preview)
        api.drag(
          m.id,
          out ? "out" : "cancel",
          p.clientX,
          p.clientY,
          offset.x,
          offset.y,
        );
      if (out || !changes.length) {
        stop();
        return;
      }
      const old = active.map(({ id, x, y, w, h }) => ({ id, x, y, w, h }));
      removeEventListener("pointermove", move);
      try {
        await patch(changes);
        const done = changes;
        history.current.push(
          reversible(
            () => patch(done),
            () => patch(old),
          ),
        );
      } finally {
        stop();
      }
    }
    addEventListener("pointermove", move);
    addEventListener("pointerup", end, { once: true });
    addEventListener("pointercancel", cancel, { once: true });
  }
  return (
    <>
      <Title day={day.day}>
        {past && (
          <button style={{ width: "auto" }} onClick={() => go()}>
            오늘로 돌아가기
          </button>
        )}
        {cal.undo && !past && !touched && (
          <button
            style={{ width: "auto" }}
            title="새벽에 보관함으로 간 어제 메모를 어제 자리 그대로 다시 꺼내 와요"
            onClick={() => action("undo")}
          >
            어제 판 되살리기
          </button>
        )}
        <button className="search-toggle" aria-label="찾기 (Ctrl+F)" aria-expanded={finding} onClick={() => (finding ? closeFind() : openFind())}>
          <Search />
        </button>
        <label className={"search ui-body" + (finding ? " open" : "")}>
          <Search />
          <input
            ref={search}
            onBlur={() => !query && closeFind()}
            placeholder={all ? "모든 날에서 찾기" : "오늘 판에서 찾기"}
            value={query}
            onChange={(e) => find(e.target.value)}
            aria-busy={preparing}
            onKeyDown={(e) => {
              if (e.key === "Enter" && hits.length) {
                const h = hits[cursor.current++ % hits.length];
                if (h.day !== day.day) go(h.day, h.id);
                else {
                  const m = day.memos.find((m) => m.id === h.id);
                  if (m) {
                    const next = { ...day };
                    reveal(next, m);
                    set(next);
                    view(centered(m));
                    select([m.id]);
                  }
                }
              }
            }}
          />
          {all && ai.ready && query.trim().length >= 2 && (
            <button className="ask" title="AI에게 묻기 (지난 메모에서 답 찾기)" aria-label="AI에게 묻기" onClick={() => void askAi()}>
              <Sparkles size={14} />
            </button>
          )}
          {preparing ? (
            <span className="preparing ui-label">검색 준비 중…</span>
          ) : (
            query &&
            !all && (
              <span className="preparing ui-label">
                {hits.length ? (
                  hits.length + "개"
                ) : elsewhere ? (
                  <button
                    title="모든 날에서 찾은 메모 보기"
                    onMouseDown={(e) => e.preventDefault()}
                    onClick={() => {
                      globalSearch(true);
                      expand(true);
                      openFind();
                    }}
                  >
                    다른 날 {elsewhere}개
                  </button>
                ) : (
                  "없음"
                )}
              </span>
            )
          )}
        </label>
        {!past && ai.ready && (
          <button aria-label="아침 정리 제안" disabled={ai.tidy?.busy || !!splitting}
            title={ai.tidy?.busy ? "정리하는 중…" : ai.tidy?.failed ? "AI 정리 다시 시도" : ai.tidy ? "오늘 정리 제안 다시 보기" : "AI로 어제 메모 정리하기"}
            onClick={() => ai.request().catch((e) => say(String(e)))}>
            <Sparkles />
          </button>
        )}
        <button aria-label="설정" className={updates.status?.ready ? "update-ready" : ""}
          title={updates.status?.ready ? "새 버전 " + updates.status.ready + " 설치 가능" : "설정"} onClick={() => (settings && !leaving ? closeSettings() : configure(true))}>
          <Settings />
        </button>
      </Title>
      <Idle />
      {answer && all && answer.q === query.trim() && (
        <div className="answer ui-body" role="status">
          <Sparkles size={16} className="spark" />
          <div>
            {answer.busy ? (
              <p className="muted">지난 메모에서 찾는 중…</p>
            ) : answer.answer ? (
              <>
                <p>{answer.answer}</p>
                <div className="sources">
                  {answer.sources?.map((s) => (
                    <button key={s.id + s.day} onClick={() => go(s.day, s.id)}>
                      {s.title} <small>{s.day.slice(5).replace("-", "/")}</small>
                    </button>
                  ))}
                </div>
              </>
            ) : (
              <p className="muted">{answer.reason ?? "메모에서 답을 찾지 못했어요"}</p>
            )}
          </div>
          <button className="x" aria-label="닫기" onClick={() => reply(undefined)}>
            <X size={14} />
          </button>
        </div>
      )}
      {!past && (
        <Schedule
          start={prefs?.start}
          end={prefs?.end}
          day={day}
          focus={focus}
        />
      )}
      {!past && !splitting && (
        // 설정을 여는 동안 띠의 펼친 목록은 숨기고, 닫으면 그대로 돌아온다(#8).
        <div ref={bands} className={"band-stack" + (settings && !leaving ? " quiet" : "")}>
          <Notices
            key={"notices" + day.today}
            today={day.today}
            alarms={day.memos.map((m) => m.alarm?.at).join()}
            go={(id) => {
              focus(id);
              select([id]);
            }}
            open={(d) => void go(d)}
          />
          <Band
            key={day.today}
            opened={ai.opened}
            request={() => ai.request().catch((e) => say(String(e)))}
            data={ai.tidy}
            setData={ai.setTidy}
            reload={reload}
            history={history}
            glow={glow}
            pack={pack}
          />
          {prefs?.morning !== false && (
            <Morning
              today={day.today}
              aiReady={ai.ready}
              go={(id) => {
                focus(id);
                select([id]);
              }}
              split={splitTodo}
              schedule={scheduleTodo}
              note={weekMemo}
            />
          )}
        </div>
      )}
      {splitting && !past && (
        <SplitPanel
          id={splitting}
          close={() => splitFor(undefined)}
          reload={reload}
          history={history}
          glow={glow}
        />
      )}
      {offer && offer.items.length > 0 && !past && !day.memos.find(m => m.id === offer.id)?.editLock && (
        <div className="offer ui-label">
          {offer.items.map((o) => (
            <button key={o.key} className="chip" onClick={() => void take(o)}>
              {o.kind === "alarm" ? <Bell size={14} /> : o.kind === "slot" ? <CalendarClock size={14} /> : <ListChecks size={14} />}
              {o.label}
            </button>
          ))}
          <button onClick={() => suggest(undefined)}>
            <X />
          </button>
        </div>
      )}
      <Archive
        data={cal}
        day={day}
        go={go}
        open={side}
        toggle={() => expand(!side)}
        hits={all && query ? hits : undefined}
      />
      {settings && (
        <section className={"panel settings ui-body" + (leaving ? " closing" : "")}>
          <div className="row head">
            <b className="ui-title">설정</b>
            <button aria-label="설정 닫기" title="닫기" onClick={closeSettings}>
              <X />
            </button>
          </div>
          {prefs && (
            <Preferences
              p={prefs}
              set={preferences}
              updates={updates}
              backups={cal.backups}
              today={day.today}
              restore={(d) => action("restore", d)}
            >
              <AiPrefs />
            </Preferences>
          )}
        </section>
      )}
      <main
        className={flash ? "roll" : ""}
        style={{
          backgroundPosition: v.x + "px " + v.y + "px",
          backgroundSize: 28 * z + "px " + 28 * z + "px",
        }}
        onPointerMove={(e) =>
          (pointer.current = { x: e.clientX, y: e.clientY })
        }
        onPointerDown={down}
        onDoubleClick={(e) => {
          if (past) return;
          const t = e.target as HTMLElement;
          if (t === e.currentTarget) create(point(e.clientX, e.clientY));
          // 묶음 틀 안 빈 곳을 두 번 누르면 그 묶음에 새 메모가 생긴다.
          else if (t.classList.contains("group-frame")) {
            const gid = t.dataset.group!;
            if (folded.has(gid)) return;
            create(point(e.clientX, e.clientY)).then((m) => patch([{ id: m.id, group: gid }]));
          }
        }}
      >
        {!day.memos.length && !past && (
          <span className="empty ui-body">
            빈 곳을 더블클릭해 첫 메모를 남겨 보세요
          </span>
        )}
        <div
          style={{
            transformOrigin: "0 0",
            transform:
              "translate(" + v.x + "px," + v.y + "px) scale(" + z + ")",
          }}
        >
          <Frames
            groups={day.groups ?? []}
            memos={day.memos}
            drawn={visible}
            fold={(gid) => {
              const groups = day.groups!.map(g => g.id === gid ? { ...g, collapsed: !g.collapsed } : g);
              select([]);
              edit(undefined);
              if (past) set({ ...day, groups });
              else void saveGroups(groups);
            }}
            past={!!past}
            rename={renameGroup}
            ungroup={ungroup}
          />
          {visible.map((m) => (
            <Card
              key={m.id}
              m={m}
              past={past ? day.day : undefined}
              bring={() => action("bring", day.day, m.id)}
              selected={
                selected.includes(m.id) ||
                hits.some((h) => h.id === m.id && h.day === day.day)
              }
              arrange={arrange}
              selectionCount={selected.includes(m.id) ? selectionCount : 0}
              blocked={lockedNotice}
              patch={(c) => {
                if (c.editLock) {
                  edit(undefined);
                  suggest(undefined);
                }
                patch([{ id: m.id, ...c }]).catch(err => say(String(err)));
              }}
              back={() => order([m.id], true)}
              remove={() => remove([m.id])}
              start={editing?.id === m.id ? editing.start : undefined}
              edit={() => edit({ id: m.id, start: performance.now() })}
              changed={changed}
              checked={(block) => checked(m.id, block)}
              join={
                !past && selected.length > 1 && selected.includes(m.id)
                  ? () => group(selected)
                  : undefined
              }
              leave={!past && m.group ? () => leave(m.id) : undefined}
              split={
                ai.ready && m.pasted && m.md.length > 500
                  ? () => splitFor(m.id)
                  : undefined
              }
            />
          ))}
        </div>
        {box && (
          <div
            className="marquee"
            style={{ left: box.x, top: box.y, width: box.w, height: box.h }}
          />
        )}
        {lines.map((l) => (
          <i
            key={l.axis}
            className={"guide " + l.axis}
            style={
              l.axis === "x"
                ? { left: l.at * z + v.x }
                : { top: l.at * z + v.y }
            }
          >
            {l.gap ? "24" : ""}
          </i>
        ))}
        {Array.from(edges).map((e) => (
          <i
            key={e}
            className="edge"
            style={{
              [e]: e === "top" ? 50 : 2,
              ...(["top", "bottom"].includes(e)
                ? { left: "50%" }
                : { top: "50%" }),
            }}
          />
        ))}
      </main>
      {keys && <Shortcuts drag={prefs?.drag ?? "pan"} close={() => showKeys(false)} />}
      {said && <div className="said ui-label" role="status">{said}</div>}
      <nav className="panel ui-label">
        <button
          aria-label="홈으로"
          onClick={() => view(fit(day.memos))}
        >
          <Home />
        </button>
        <button aria-label="축소" onClick={() => zoom(z - 0.1)}>
          <Minus />
        </button>
        {Math.round(z * 100)}%
        <button aria-label="확대" onClick={() => zoom(z + 0.1)}>
          <Plus />
        </button>
        <button
          disabled={past}
          onClick={() =>
            create(middle())
          }
        >
          <Plus />새 메모
        </button>
        <button aria-label="단축키" title="단축키 (Ctrl+/)" onClick={() => showKeys(true)}>
          <Keyboard />
        </button>
      </nav>
    </>
  );
}
