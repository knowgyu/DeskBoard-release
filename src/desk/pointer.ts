import { useEffect, useRef, useState } from "react";
import { pull, stretch } from "../board/resize";
import { snap, snapResize, type Guide, type Rect } from "../board/snap";
import { api } from "../ipc";
import type { Memo } from "../model";
import { LOCKED, type Desk, type Patch } from "./desk";
import type { Memos } from "./memos";
import { settleIn } from "./motion";
import { dropTime } from "./slots";

type Down = React.PointerEvent<HTMLElement>;
const toggled = (ids: string[], id: string) => (ids.includes(id) ? ids.filter((i) => i !== id) : [...ids, id]);

/** 판 위에서 누르고 끄는 일: 고르기, 상자 선택, 판 이동, 메모·묶음 옮기기, 크기 바꾸기, 창 밖으로 꺼내기. */
export function usePointer(desk: Desk, memos: Memos, visible: Memo[]) {
  const [lines, setLines] = useState<Guide[]>([]);
  /** 안내선이 그대로면 판을 다시 그리지 않는다. */
  const guide = (next: Guide[]) =>
    setLines((was) =>
      was.length === next.length && was.every((l, i) => l.axis === next[i].axis && l.at === next[i].at && l.gap === next[i].gap) ? was : next,
    );
  const [box, setBox] = useState<Rect | null>(null);
  const space = useSpace();

  function down(e: Down) {
    const { day, past, selected, select } = desk;
    const target = e.target as Element;
    // 가운데 버튼은 어디서 눌러도 판을 옮긴다.
    const middle = e.button === 1;
    if ((e.button && !middle) || (!middle && !target.closest(".grip") && target.closest("a,button,label,.edit,form,.menu"))) return;
    if (middle) e.preventDefault();
    const el = middle ? null : target.closest("article");
    // 묶음 틀의 바탕이나 이름표를 끌면 묶음 전체가 움직인다.
    const frame = middle || el || past || target.closest("input,button") ? null : target.closest<HTMLElement>(".group-frame");
    const crew = frame ? day!.memos.filter((a) => !a.torn && a.group === frame.dataset.group) : [];
    const m = frame ? [...crew].sort((a, b) => a.y - b.y || a.x - b.x)[0] : visible.find((m) => m.id === el?.dataset.id);
    if (past && m) return;
    // 빈 곳 끌기: 설정이 "판 이동"이면 Ctrl+끌기로 상자 선택,
    // "상자 선택"이면 그냥 끌기가 상자다(Space·가운데 버튼은 판 이동).
    if (!m && !middle && (desk.prefs?.drag === "select" ? !space.current : e.ctrlKey)) return marquee(e);
    if (!m) {
      select([]);
      return pan(e);
    }
    if (e.ctrlKey) return select(toggled(selected, m.id));
    if (frame && day!.memos.some((a) => a.group === frame.dataset.group && a.editLock)) return desk.say(LOCKED);
    if (m.editLock) {
      select(e.shiftKey ? toggled(selected, m.id) : [m.id]);
      return desk.say(LOCKED);
    }
    // 고른 메모가 여럿이면 옮기기도, 가장자리로 크기 바꾸기도 모두 같이 한다.
    const ids = frame ? crew.map((a) => a.id) : selected.includes(m.id) ? desk.writable(selected) : [m.id];
    select(ids);
    memos.order(ids);
    drag(e, m, ids, frame, el);
  }

  /** 상자에 걸친 메모를 고른다. Shift를 같이 누르면 지금 고른 것에 더한다. */
  function marquee(e: Down) {
    const { clientX: x, clientY: y } = e;
    const keep = e.shiftKey ? desk.selected : [];
    const nodes = Array.from(e.currentTarget.querySelectorAll<HTMLElement>("main article[data-id]"));
    track({
      move(p) {
        const r = { x: Math.min(x, p.clientX), y: Math.min(y, p.clientY), w: Math.abs(p.clientX - x), h: Math.abs(p.clientY - y) };
        setBox(r);
        const hit = nodes.filter((n) => {
          const b = n.getBoundingClientRect();
          return b.left < r.x + r.w && b.right > r.x && b.top < r.y + r.h && b.bottom > r.y;
        });
        desk.select([...new Set([...keep, ...hit.map((n) => n.dataset.id!)])]);
      },
      end: () => setBox(null),
      cancel: () => setBox(null),
    });
  }

  function pan(e: Down) {
    const { clientX: x, clientY: y } = e;
    const from = desk.v;
    let next = from;
    let moved = false;
    hold(e, e.currentTarget);
    track({
      move(p) {
        if (!moved && Math.hypot(p.clientX - x, p.clientY - y) < 4) return;
        moved = true;
        next = { ...from, x: from.x + p.clientX - x, y: from.y + p.clientY - y };
        desk.view(next, false);
      },
      end: () => moved && desk.view(next),
      cancel: () => desk.view(from, false),
    });
  }

  function drag(e: Down, m: Memo, ids: string[], frame: HTMLElement | null, el: Element | null) {
    const { day, z, point, select } = desk;
    const { clientX: x, clientY: y, currentTarget: root } = e;
    const target = e.target as Element;
    const edge = target.closest<HTMLElement>(".grip")?.dataset.edge ?? "";
    // 메모 하나를 옮기는 중일 때만 시간표에 놓거나 창 밖으로 꺼낸다.
    const single = !edge && !frame && ids.length === 1;
    // Shift+누르기: 끌지 않고 떼면 선택에 넣고 빼기, 끌면 가로·세로 한 방향으로만 옮긴다.
    const before = desk.selected;
    const shift = e.shiftKey && !frame;
    const nodes = new Map(Array.from(root.querySelectorAll("article")).map((a) => [a.dataset.id, a]));
    // 끄는 동안 DOM 높이가 바뀌므로 시작할 때 한 번만 잰다.
    const rectOf = (a: Memo): Rect => ({ x: a.x, y: a.y, w: a.w, h: nodes.get(a.id)?.offsetHeight ?? a.h ?? 172 });
    const others = visible.filter((a) => !ids.includes(a.id)).map(rectOf);
    const active = day!.memos.filter((a) => ids.includes(a.id)).map((a) => ({ a, rect: rectOf(a), node: nodes.get(a.id) }));
    const main = rectOf(m);
    const at = point(x, y);
    const offset = { x: at.x - m.x, y: at.y - m.y };
    let preview = false;
    let out = false;
    let moved = false;
    let changes: Patch[] = [];
    /** 지금 붙어 있는 선과, 바로 전에 그린 자리. */
    let held = { x: "", y: "" };
    let last = { x: m.x, y: m.y };
    const tear = (op: string, p: PointerEvent) => api.drag(m.id, op, p.clientX, p.clientY, offset.x, offset.y);

    /** 끄는 메모를 다른 메모의 가장자리·크기에 붙이고, 붙은 만큼을 고른 메모 모두에 쓴다. */
    function resize(dx: number, dy: number, free: boolean) {
      const lead = snapResize(pull(main, edge, dx, dy), edge, others, z, free);
      guide(lead.guides);
      const grow = { w: lead.w - main.w, h: lead.h - main.h };
      changes = active.map(({ a, rect, node }) => {
        const d = stretch(rect, edge, grow, a.id === m.id ? undefined : lead, 8 / z);
        node?.classList.add("moving");
        if (node) for (const [css, v] of [["width", d.w], ["height", d.h], ["left", d.x], ["top", d.y]] as const) if (v != null) node.style[css] = v + "px";
        return { id: a.id, ...d };
      });
    }
    function shiftAll(dx: number, dy: number, p: PointerEvent) {
      // Shift를 누르는 동안은 많이 움직인 쪽(가로 또는 세로) 한 방향으로만 옮긴다.
      const lock = p.shiftKey ? (Math.abs(dx) >= Math.abs(dy) ? "x" : "y") : "";
      const r = snap({ ...main, x: m.x + (lock === "y" ? 0 : dx), y: m.y + (lock === "x" ? 0 : dy) }, others, z, p.altKey);
      if (lock === "x") r.y = m.y;
      if (lock === "y") r.x = m.x;
      // 고정한 축의 가이드선은 지운다(세로로만 움직이면 가로 맞춤선만 남긴다).
      guide(lock ? r.guides.filter((g) => g.axis === lock) : r.guides);
      const by = "translate(" + (r.x - m.x) + "px," + (r.y - m.y) + "px)";
      if (frame) frame.style.transform = by;
      const line = (axis: "x" | "y") => {
        const g = lock && lock !== axis ? undefined : r.guides.find((g) => g.axis === axis);
        return g ? String(g.at) : "";
      };
      const now = { x: line("x"), y: line("y") };
      // 새 선에 막 붙은 방향만 튕긴다. 빠르게 끌어도 튕기는 거리는 자석이 당기는 거리(8px)까지다.
      const pulled = (axis: "x" | "y") =>
        now[axis] && now[axis] !== held[axis] ? Math.max(-8 / z, Math.min(8 / z, last[axis] - r[axis])) : 0;
      settleIn(frame ? [frame, ...active.map((a) => a.node)] : active.map((a) => a.node), { x: pulled("x"), y: pulled("y") });
      held = now;
      last = { x: r.x, y: r.y };
      changes = active.map(({ a, node }) => {
        node?.classList.add("moving");
        if (node) node.style.transform = by;
        return { id: a.id, x: a.x + r.x - m.x, y: a.y + r.y - m.y };
      });
    }
    /** 끄는 동안 직접 바꾼 모양을 지운다. 새 자리는 React가 그린다. */
    function settle() {
      guide([]);
      if (frame) frame.style.transform = "";
      for (const { a, node } of active) {
        if (!node) continue;
        node.classList.remove("moving");
        node.style.transform = "";
        node.style.left = a.x + "px";
        node.style.top = a.y + "px";
        node.style.width = a.w + "px";
        node.style.height = a.h ? a.h + "px" : "";
      }
    }
    hold(e, el ?? root);
    const stop = track({
      move(p) {
        const dx = (p.clientX - x) / z;
        const dy = (p.clientY - y) / z;
        if (!moved && Math.hypot(dx, dy) * z < 4) return;
        moved = true;
        if (!edge && !frame) dropTime(p.clientX, p.clientY);
        const outside = p.clientX < 0 || p.clientX > innerWidth || p.clientY < 0 || p.clientY > innerHeight;
        if (single && outside) {
          if (m.file && target.closest(".memo-body")) {
            stop();
            settle();
            void api.dragFile(m.id).then((r) => {
              // 다른 프로그램에 놓지 않았으면 창 밖 메모로 꺼낸다.
              if (/^cancel(l?ed)?$/i.test(r.result)) void tear("out", p);
            });
            return;
          }
          preview = out = true;
          void tear("preview", p);
          return;
        }
        if (out) {
          void api.drag(m.id, "hide");
          out = false;
        }
        if (edge) resize(dx, dy, p.altKey);
        else shiftAll(dx, dy, p);
      },
      cancel() {
        settle();
        if (preview) void api.drag(m.id, "cancel");
      },
      async end(p) {
        if (!moved) {
          settle();
          if (shift) select(toggled(before, m.id));
          return;
        }
        if (!edge && !frame && dropTime(p.clientX, p.clientY, m)) {
          if (preview) void api.drag(m.id, "cancel");
          return settle();
        }
        if (preview) void tear(out ? "out" : "cancel", p);
        if (out || !changes.length) return settle();
        try {
          await memos.move(changes, active.map(({ a: { id, x, y, w, h } }) => ({ id, x, y, w, h })));
        } finally {
          settle();
        }
      },
    });
  }
  return { down, lines, box };
}

/** 시험이 만든 이벤트에는 잡을 포인터가 없다. */
function hold(e: Down, el: Element) {
  if (e.isTrusted) el.setPointerCapture(e.pointerId);
}
/** 손을 뗄 때까지 따라간다. 부르면 그만 따라간다. */
function track(on: { move: (p: PointerEvent) => void; end: (p: PointerEvent) => unknown; cancel: () => void }) {
  const stop = () => {
    removeEventListener("pointermove", on.move);
    removeEventListener("pointerup", end);
    removeEventListener("pointercancel", cancel);
  };
  const end = (p: PointerEvent) => (stop(), on.end(p));
  const cancel = () => (stop(), on.cancel());
  addEventListener("pointermove", on.move);
  addEventListener("pointerup", end);
  addEventListener("pointercancel", cancel);
  return stop;
}

/** Space를 누르고 있는 동안은 빈 곳 끌기가 늘 판 이동이다. */
function useSpace() {
  const space = useRef(false);
  useEffect(() => {
    const hold = (on: boolean) => {
      space.current = on;
      document.body.classList.toggle("panning", on);
    };
    const writing = (e: KeyboardEvent) =>
      (e.target as Element)?.closest?.("input,textarea,select,[contenteditable=true],.edit");
    const down = (e: KeyboardEvent) => {
      if (e.code !== "Space" || writing(e)) return;
      e.preventDefault();
      hold(true);
    };
    const up = (e: KeyboardEvent) => e.code === "Space" && hold(false);
    const reset = () => hold(false);
    const auto = (e: MouseEvent) => e.button === 1 && e.preventDefault();
    addEventListener("keydown", down);
    addEventListener("keyup", up);
    addEventListener("blur", reset);
    addEventListener("mousedown", auto);
    return () => {
      removeEventListener("keydown", down);
      removeEventListener("keyup", up);
      removeEventListener("blur", reset);
      removeEventListener("mousedown", auto);
    };
  }, []);
  return space;
}
