import { align, type Mode } from "../board/align";
import { sheetWidth } from "../board/paste";
import { api } from "../ipc";
import { keeper } from "../memo/keep";
import { LONG, SHORT } from "../memo/Card";
import { convert } from "../memo/convert";
import { markdown, toggle } from "../memo/render";
import { colors, type Block, type Memo, type Point } from "../model";
import { LOCKED, type Desk, type Patch } from "./desk";

/** 화면에 그려진 메모 높이. 내용에 맞춘 메모는 저장된 높이가 없다. */
const drawnHeights = () =>
  new Map(Array.from(document.querySelectorAll<HTMLElement>("article[data-id]"), (n) => [n.dataset.id, n.offsetHeight]));
let nudging: { ids: string; at: number; turn: number; now: Patch[] } | undefined;

export type Memos = ReturnType<typeof memoActions>;
/** 메모를 만들고, 지우고, 옮기는 일. 바꾼 것은 모두 되돌리기에 적는다. */
export function memoActions(desk: Desk) {
  const { day, past, selected, history, say, guard, writable, find, add, drop, patch, changed, clear } = desk;
  const chosen = () => day!.memos.filter((m) => selected.includes(m.id) && !m.editLock);

  // ---------- 만들기와 지우기 ----------
  async function gone(ids: string[]) {
    guard(ids);
    // 그 사이 따로 지운 메모는 건너뛴다.
    const here = ids.filter((id) => find(id));
    if (here.length) await api.remove(here);
    drop(here);
  }
  async function revive(ids: string[]) {
    await api.restore(ids);
    for (const id of ids) await keeper.revived(id);
    await desk.refresh();
  }
  /** 새로 놓은 메모들(새 메모, 붙여넣기, 파일)을 되돌리기 한 번으로 뺄 수 있게 한다. */
  function placed(ids: string[]) {
    if (!ids.length) return;
    history.record(
      () => revive(ids),
      async () => {
        await gone(ids);
        say("메모 추가를 되돌렸어요 · Ctrl+Y로 다시 넣을 수 있어요");
      },
    );
  }
  async function create(at: Point, kind = "text", payload?: unknown, todo = false, record = true) {
    if (past) throw Error();
    desk.markTouched();
    const start = performance.now();
    let m = await api.create(at, kind, payload);
    if (todo) {
      const blocks = [{ type: "checkListItem", props: { checked: false }, content: [], children: [] }] as Block[];
      m = await keeper.save(m, blocks, "- [ ] ");
    }
    add(m);
    if (record) placed([m.id]);
    if (payload && kind === "text") {
      desk.written.current?.(m);
      shorten(m.id);
    }
    if (payload === undefined) desk.edit({ id: m.id, start });
    return m;
  }
  /** 붙인 글이 아주 길면 메모 높이를 멈추고 안에서 스크롤한다. */
  function shorten(id: string) {
    requestAnimationFrame(() =>
      requestAnimationFrame(() => {
        if ((drawnHeights().get(id) ?? 0) > LONG) void patch([{ id, h: SHORT }]);
      }),
    );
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
    const { blocks, md } = (await convert()).table(rows);
    const made = await api.create(at, "text", "");
    const m = await keeper.save(made, blocks, md);
    const w = sheetWidth(rows);
    await api.layout([{ id: m.id, w }]);
    desk.markTouched();
    add({ ...m, w });
    placed([m.id]);
    shorten(m.id);
  }
  /** 이미 저장된 메모를 판에 올린다. */
  function put(m: Memo) {
    desk.markTouched();
    add(m);
    placed([m.id]);
  }
  async function remove(ids: string[]) {
    ids = writable(ids);
    if (!ids.length) return say(LOCKED);
    await gone(ids);
    history.record(() => gone(ids), () => revive(ids));
    desk.select([]);
  }
  async function duplicate(ids: string[]) {
    const made: Memo[] = [];
    for (const m of day!.memos.filter((m) => ids.includes(m.id))) {
      if (m.kind === "image" || !m.blocks) continue;
      const payload = m.kind === "file" ? m.file?.path : m.kind === "link" ? m.url : "";
      let c = await api.create({ x: m.x + 24, y: m.y + 24 }, m.kind, payload, m.id);
      if (m.kind === "text") c = await keeper.save(c, m.blocks, m.md);
      const look = { id: c.id, color: m.color, w: m.w, h: m.h };
      await api.layout([look]);
      made.push({ ...c, ...look });
    }
    if (!made.length) return;
    const copies = made.map((m) => m.id);
    add(...made);
    desk.select(copies);
    history.record(() => revive(copies), () => gone(copies));
  }

  // ---------- 모양과 자리 ----------
  /** 바꾸고 되돌리기에 적는다. */
  async function move(next: Patch[], old: Patch[]) {
    await patch(next);
    history.record(() => patch(next), () => patch(old));
  }
  const spots = (ms: Memo[], mode: Mode) => {
    const heights = drawnHeights();
    return align(ms.map((m) => ({ id: m.id, x: m.x, y: m.y, w: m.w, h: heights.get(m.id) ?? m.h ?? 172 })), mode);
  };
  async function arrange(mode: Mode) {
    const ms = chosen().filter((m) => !m.torn);
    const next = spots(ms, mode);
    if (next.length) await move(next, ms.map(({ id, x, y, w, h }) => ({ id, x, y, w, h })));
  }
  /** 묶음 제안을 받은 뒤 흩어진 메모를 바둑판으로 모은다. 되돌리기는 받기 되돌리기가 판 전체로 한다. */
  async function pack(ids: string[]) {
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    const ms = (desk.latest.current?.memos ?? []).filter((m) => ids.includes(m.id) && !m.editLock && !m.torn && !m.pinned);
    const next = spots(ms, "grid");
    if (next.length) await patch(next);
  }
  /** 방향키로 조금 옮긴다. 이어서 누른 것은 되돌리기 하나로 친다. 그 사이 되돌리거나 다른 일을 했으면 새로 센다(#29). */
  async function nudge(dx: number, dy: number) {
    const ms = chosen().filter((m) => !m.torn);
    if (!ms.length) return;
    const ids = ms.map((m) => m.id).join();
    const now = ms.map((m) => ({ id: m.id, x: m.x + dx, y: m.y + dy }));
    await patch(now);
    if (nudging?.ids === ids && nudging.turn === history.turn() && performance.now() - nudging.at < 800) {
      nudging.at = performance.now();
      nudging.now = now;
      return;
    }
    const old = ms.map(({ id, x, y }) => ({ id, x, y }));
    const n = (nudging = { ids, at: performance.now(), turn: 0, now });
    history.record(() => patch(n.now), () => patch(old));
    n.turn = history.turn();
  }
  function paint(color: (typeof colors)[number]) {
    const old = chosen().map((m) => ({ id: m.id, color: m.color }));
    if (!old.length) return say(LOCKED);
    void move(old.map((o) => ({ id: o.id, color })), old);
  }
  /** 누른 메모를 맨 앞으로(back이면 맨 뒤로). 내용을 고친 게 아니라 하루 넘기기 되돌리기 버튼은 그대로 둔다. */
  function order(ids: string[], back = false) {
    if (past || !ids.length || writable(ids).length !== ids.length) return;
    const byZ = (a: Memo, b: Memo) => a.z - b.z;
    const rest = day!.memos.filter((m) => !ids.includes(m.id)).sort(byZ);
    const mine = day!.memos.filter((m) => ids.includes(m.id)).sort(byZ);
    const top = rest.reduce((n, m) => Math.max(n, m.z), 0);
    if (!back && mine.every((m) => m.z > top)) return;
    const bottom = rest.reduce((n, m) => Math.min(n, m.z), 0);
    // 잠긴 메모는 순서 값도 바꿀 수 없어, 그때는 고른 것만 끝으로 보낸다.
    const changes = rest.some((m) => m.editLock)
      ? mine.map((m, i) => ({ id: m.id, z: back ? bottom - mine.length + i : top + 1 + i }))
      : (back ? [...mine, ...rest] : [...rest, ...mine])
          .map((m, i) => ({ id: m.id, z: i + 1, was: m.z }))
          .filter((c) => c.was !== c.z)
          .map(({ id, z }) => ({ id, z }));
    api.layout(changes).catch(() => {});
    desk.show(changes);
  }

  /** 체크박스를 누른 것도 되돌린다. 그 사이 글을 고쳤어도 그 줄만 다시 바꾼다. */
  function checked(memo: string, block: string) {
    const flip = async () => {
      const m = find(memo);
      if (!m?.blocks) return;
      guard([memo]);
      const b = toggle(m.blocks, block);
      changed(await keeper.save(m, b, markdown(b, m.md)));
    };
    history.record(flip, flip);
  }

  /** 쓰고 있는 메모 옆에 파일을 놓을 자리. */
  const beside = (m: Memo) => clear({ x: m.x + m.w + 24, y: m.y });
  return { create, gone, revive, files, sheet, put, remove, duplicate, arrange, pack, nudge, paint, order, move, checked, beside };
}
