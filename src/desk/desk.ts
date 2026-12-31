import { useEffect, useRef, useState } from "react";
import { api, type Calendar, type Prefs } from "../ipc";
import { centered } from "./fit";
import type { Day, Layout, Memo, Point } from "../model";
import { load } from "./load";
import { duration, sweep } from "./motion";
import { keeper } from "../memo/keep";
import { createRewrite } from "./rewrite";
import { createHistory } from "./undo";
import { createViews, sameView } from "./views";

export type Patch = { id: string } & Partial<Layout>;
/** 판의 상태와, 모든 기능이 같이 쓰는 기본 동작. 기능은 Board.tsx가 아니라 이것을 받아 쓴다. */
export type Desk = ReturnType<typeof useDesk>;

export const LOCKED = "편집 잠금을 먼저 풀어 주세요";

export function useDesk() {
  const [prefs, setPrefs] = useState<Prefs>();
  const [day, set] = useState<Day>();
  const [cal, setCal] = useState<Calendar>({ days: [], backups: [], undo: false });
  const [selected, select] = useState<string[]>([]);
  /** 찾기·알림으로 데려온 메모. 다른 것을 고를 때까지 맨 앞에 보인다. 저장된 쌓임 순서(z)는 그대로다. */
  const [raised, raise] = useState<{ id: string }>();
  useEffect(() => raise((r) => (r && selected.includes(r.id) ? r : undefined)), [selected]);
  const [editing, edit] = useState<{ id: string; start: number }>();
  const [said, setSaid] = useState("");
  /** 하루를 넘기는 동안 새 날짜(넘기기 연출). */
  const [rolling, roll] = useState<string>();
  // 하루 넘기기 되살리기 버튼은 오늘 판을 한 번 고치면 숨긴다(#10).
  const [touched, touch] = useState(false);
  const past = !!day && day.day !== day.today;
  /** 기다렸다 이어지는 일(저장 뒤, 되돌리기)은 그릴 때의 day가 아니라 이것을 본다. */
  const latest = useRef(day);
  latest.current = day;
  const history = useRef(createHistory()).current;
  const views = useRef(createViews(api.view)).current;
  /** 마지막 마우스 자리. 붙여넣기가 여기에 놓는다. */
  const mouse = useRef({ x: innerWidth / 2, y: innerHeight / 2 });
  /** 글이 바뀐 메모를 알려 받을 곳(다음 행동 제안). */
  const written = useRef<(m: Memo) => void>();
  const sayTimer = useRef<number>();

  /** 잠깐 뜨는 한 줄 안내(복사했어요 등). */
  function say(t: string) {
    setSaid(t);
    clearTimeout(sayTimer.current);
    sayTimer.current = window.setTimeout(() => setSaid(""), 1600);
  }

  // ---------- 편집 잠금 ----------
  function writable(ids: string[]) {
    const locked = new Set(latest.current?.memos.filter((m) => m.editLock).map((m) => m.id));
    return ids.filter((id) => !locked.has(id));
  }
  function guard(ids: string[]) {
    if (writable(ids).length !== ids.length) throw new Error(LOCKED);
  }

  // ---------- 메모 바꾸기 ----------
  const markTouched = () => {
    if (touched || !day) return;
    localStorage.setItem("touched:" + day.today, "1");
    touch(true);
  };
  const find = (id: string) => latest.current?.memos.find((m) => m.id === id);
  const add = (...ms: Memo[]) => set((d) => d && { ...d, memos: [...d.memos, ...ms] });
  const drop = (ids: string[]) => set((d) => d && { ...d, memos: d.memos.filter((m) => !ids.includes(m.id)) });
  /** 화면만 바꾼다. 저장까지 하려면 patch. */
  function show(changes: Patch[]) {
    const byId = new Map(changes.map((c) => [c.id, c]));
    set((d) => d && { ...d, memos: d.memos.map((m) => (byId.has(m.id) ? { ...m, ...byId.get(m.id) } : m)) });
  }
  async function patch(changes: Patch[]) {
    if (!past) markTouched();
    await api.layout(changes);
    show(changes);
  }
  /** 글이 바뀌었을 때: 글만 바꿔 넣는다. 편집기는 편집을 시작할 때의 메모를 들고 있어서,
   *  자리·크기까지 덮으면 편집 중에 늘린 폭이 저장 때마다 옛 폭으로 돌아갔다가 다시 늘어난다. */
  function changed(m: Memo) {
    markTouched();
    written.current?.(m);
    const { id, blocks, md, md_changed, edited, kind, url, file, locked, lockedBy } = m;
    const text = { blocks, md, md_changed, edited, kind, url, file, locked, lockedBy };
    set((d) => d && { ...d, memos: d.memos.map((o) => (o.id === id ? { ...o, ...text } : o)) });
  }
  /** 지금 메모. 아직 저장하지 못한 글이 있으면 그 글이 들어 있다. */
  const now = (id: string) => {
    const m = find(id);
    return m && { ...m, ...keeper.unsaved(id) };
  };
  const rewrite = createRewrite({ now, save: async (m, blocks, md) => changed(await keeper.save(m, blocks, md)), history });

  // ---------- 보기 ----------
  const v = day?.view ?? { x: 0, y: 0, zoom: 1 };
  const z = v.zoom;
  /** 화면 좌표 → 판 좌표. */
  const point = (x: number, y: number) => ({ x: (x - v.x) / z, y: (y - v.y) / z });
  function view(next: Day["view"], save = true) {
    set((d) => (d && !sameView(d.view, next) ? { ...d, view: next } : d));
    // 띠처럼 오래 걸어 둔 곳에서도 부르므로 그릴 때가 아니라 지금의 날을 본다.
    const now = latest.current;
    if (save && now && now.day === now.today) views.put(now.day, next);
  }
  function zoom(n: number, x = innerWidth / 2, y = innerHeight / 2) {
    n = Math.min(2, Math.max(0.25, n));
    // 끝까지 확대하거나 줄인 뒤에는 자리도 그대로다.
    if (n === z) return;
    const at = point(x, y);
    view({ x: x - at.x * n, y: y - at.y * n, zoom: n });
  }
  /** 같은 자리에 이미 메모가 있으면 오른쪽 아래로 28px씩 비킨 자리. */
  function clear(p: Point, tries = 40) {
    const taken = () =>
      latest.current?.memos.some((m) => !m.torn && Math.abs(m.x - p.x) < 8 && Math.abs(m.y - p.y) < 8);
    for (let i = 0; i < tries && taken(); i++) p = { x: p.x + 28, y: p.y + 28 };
    return p;
  }
  /** Ctrl+N·"새 메모" 자리: 화면 가운데. 그 자리에 이미 메모가 있으면 비켜서
   *  이어서 쓴 메모가 앞 메모를 통째로 덮지 않게 한다(#11). 더블클릭 자리는 건드리지 않는다. */
  const middle = ({ x, y, zoom } = latest.current?.view ?? v) => {
    // 처음 한 번 걸어 둔 곳에서도 부르므로 그릴 때가 아니라 지금 보는 자리를 쓴다.
    return clear({ x: (innerWidth / 2 - x) / zoom - 120, y: (innerHeight / 2 - y) / zoom - 48 }, 8);
  };
  function reveal(d: Day, m: Memo) {
    if (!m.group || !d.groups?.some((g) => g.id === m.group && g.collapsed)) return;
    d.groups = d.groups.map((g) => (g.id === m.group ? { ...g, collapsed: false } : g));
    if (d.day === d.today) void api.groups(d.groups);
  }
  /** 메모를 가운데로 보이고 잠깐 반짝인다. */
  function focus(id: string, alarm = false) {
    raise({ id });
    set((d) => {
      const m = d?.memos.find((m) => m.id === id);
      return !d || !m || m.torn ? d : { ...d, view: centered(m) };
    });
    requestAnimationFrame(() => {
      const el =
        document.querySelector('[data-id="' + CSS.escape(id) + '"]') ??
        document.querySelector('[data-slot="' + CSS.escape(id) + '"]');
      el?.classList.add("ringing");
      setTimeout(() => el?.classList.remove("ringing"), alarm ? 10000 : 800);
    });
  }
  function glow(ids: string[]) {
    select(ids);
    setTimeout(() => select([]), 600);
  }

  // ---------- 날 옮기기 ----------
  /** 하루를 불러온다. 아직 저장하지 않았거나 불러오는 사이 옮긴 자리를 옛 자리로 되돌리지 않는다. */
  async function fetch(date?: string) {
    await views.flush();
    const turn = views.turn();
    const d = await load(date);
    if (d.day !== d.today) return d;
    const now = latest.current;
    if (turn !== views.turn() && now?.day === d.day) d.view = now.view;
    else views.seen(d.day, d.view);
    return d;
  }
  /** 날을 고르거나 고른 날에 닿을 때마다 하나씩 는다. 기다리는 사이 달라졌으면 그 답은 버린다(#31). */
  const trip = useRef(0);
  /** 날을 골라 연 횟수. 달력은 이때마다 연 판의 달로 돌아온다(#30). */
  const [visit, arrive] = useState(0);
  async function go(date?: string, id?: string) {
    // 되돌리기 기록은 그대로 둔다: 메모를 지우고 지난 판을 보고 와도 Ctrl+Z로 되살린다.
    edit(undefined);
    select([]);
    const mine = ++trip.current;
    const d = await fetch(date);
    if (trip.current !== mine) return;
    trip.current++;
    const m = d.memos.find((m) => m.id === id);
    if (m) {
      reveal(d, m);
      d.view = centered(m);
      select([m.id]);
      raise({ id: m.id });
    }
    set(d);
    arrive((n) => n + 1);
  }
  /** 켜 둔 채 날이 바뀌었다. 오늘 판을 보고 있었으면 보관되는 메모를 달력 쪽으로 보낸 뒤 새 판을 그린다. */
  async function rollover() {
    const seen = latest.current;
    edit(undefined);
    try {
      if (seen && seen.day === seen.today && duration("--dur-rollover")) {
        const next = await api.day();
        await sweep(new Set(next.memos.map((m) => m.id)), () => roll(next.day));
      }
    } finally {
      await go();
      roll(undefined);
    }
  }
  /** 오늘 판을 다시 읽는다. 그 사이 다른 날로 갔으면 그 날을 그대로 둔다. */
  async function refresh() {
    const was = trip.current;
    const d = await fetch();
    if (trip.current === was) set(d);
  }
  /** 달력을 읽는 일은 차례로 한다. 먼저 읽은 옛 제목이 나중에 와서 새 제목을 덮지 않는다. */
  const reading = useRef<Promise<unknown>>(Promise.resolve());
  const inTurn = (read: () => Promise<void>) => {
    const done = reading.current.then(read);
    reading.current = done.catch(() => {});
    return done;
  };
  const calendar = () => inTurn(async () => setCal(await api.calendar()));
  /** 글을 저장하면 달력의 오늘 제목만 다시 읽는다. 이어진 저장은 마지막에 한 번(#32). */
  const retitling = useRef<number>();
  function retitle() {
    clearTimeout(retitling.current);
    retitling.current = window.setTimeout(() => {
      const today = latest.current?.today;
      if (!today) return;
      void inTurn(async () => {
        const e = await api.calendarDay(today);
        const plain = JSON.stringify(e);
        setCal((c) => (!e || c.days.every((o) => o.day !== today || JSON.stringify(o) === plain) ? c : { ...c, days: c.days.map((o) => (o.day === today ? e : o)) }));
      }).catch(() => {});
    }, 300);
  }
  async function reload() {
    await refresh();
    await calendar();
  }

  useEffect(() => {
    if (day) touch(localStorage.getItem("touched:" + day.today) === "1");
  }, [day?.today]);
  useEffect(() => {
    void api.prefs().then(setPrefs);
    // 제자리에 저장할 수 없게 된 글은 원래 메모 옆에 새 메모로 남긴다.
    keeper.onHomeless(async ({ memo, blocks, md }, into) => {
      const was = find(memo.id);
      const at = was ? { x: was.x + was.w + 24, y: was.y } : middle((latest.current ?? (await api.day())).view); // 켤 때는 판을 그리기 전이다
      let m = into ?? (await api.create(clear(at), "text", md));
      const saved = api.save(m, blocks, md);
      m = into ? await saved : await saved.catch(() => m);
      return m;
    }, () => {
      if (!latest.current || latest.current.day === latest.current.today) void refresh();
    });
    // 지난번에 저장하지 못하고 꺼진 글이 있으면 먼저 저장하고 그린다.
    void api.unsaved().then(keeper.restore).catch(() => {}).then(refresh);
    const events = [
      api.on<Memo>("memo_changed", (saved) => {
        retitle();
        // 체크를 이어 누르면 앞의 저장이 끝났다는 소식이 뒤늦게 온다. 아직 저장하지 못한 더 새 글을 덮지 않는다.
        const m = { ...saved, ...keeper.unsaved(saved.id) };
        set((d) => (d && d.day === d.today ? { ...d, memos: d.memos.map((o) => (o.id === m.id ? m : o)) } : d));
        // 꺼낸 창이 새로 만든 메모는 판이 모른다. 판이 방금 만든 것은 곧 더해지므로 잠깐 기다렸다 본다.
        setTimeout(() => {
          const d = latest.current;
          if (d && d.day === d.today && !find(m.id)) void refresh();
        }, 500);
      }),
      api.on<Prefs>("preferences", setPrefs),
      api.on<{ id: string; memo: string | null }>("alarm", (e) => focus(e.memo ?? e.id, true)),
      api.on("day_changed", () => {
        // 판이 통째로 바뀌면 전에 하던 일은 되돌릴 수 없다.
        history.forget();
        void rollover();
      }),
      api.on<string>("store_error", (msg) => Promise.reject(msg)),
    ];
    return () => events.forEach((p) => p.then((off) => off()));
  }, []);
  // 아무것도 안 쓰고 편집을 끝낸 새 메모는 남기지 않는다(#4). 편집기 저장이 끝난 뒤에 본다.
  const wasEditing = useRef<string>();
  useEffect(() => {
    const prev = wasEditing.current;
    wasEditing.current = editing?.id;
    if (!prev || prev === editing?.id) return;
    const t = setTimeout(() => {
      const m = find(prev);
      if (!m || m.kind !== "text" || m.editLock || m.pinned || m.torn || m.alarm) return;
      if (m.md.replace(/^\s*[-*+] \[[ xX]?\]\s*$/gm, "").trim()) return;
      if (latest.current?.day !== latest.current?.today) return;
      void api.remove([prev]).then(() => drop([prev]));
    }, 400);
    return () => clearTimeout(t);
  }, [editing?.id]);

  return {
    prefs, setPrefs, day, set, past, latest, cal, calendar, history, mouse, written, rolling, touched, markTouched,
    selected, select, raised, raise, editing, edit, said, say,
    writable, guard, find, now, add, drop, show, patch, changed, rewrite,
    v, z, point, view, settle: views.flush, zoom, clear, middle, reveal, focus, glow,
    go, visit, refresh, reload,
  };
}
