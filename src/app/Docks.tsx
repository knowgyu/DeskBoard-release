import { useEffect, useRef, useState } from "react";
import { AppWindow, ArrowUpRight } from "lucide-react";
import { api, type Docked } from "../ipc";
import { uncovered, type Rect } from "../board/cover";
import type { Day, Point } from "../model";
import "../styles/docks.css";

type Spot = Point & { w: number };
/** 카드 하나의 자리. fit이 메모와 함께 셀 수 있게 h를 넣는다. */
export type Dock = Docked & { box: Spot & { h: number } };
const HEAD = 44;
const FOOT = 12;
const SIDE = 12;
const tall = (w: number, d: { w: number; h: number }) => HEAD + FOOT + ((w - SIDE * 2) * d.h) / Math.max(1, d.w);
const rectOf = (el: Element): Rect => {
  const r = el.getBoundingClientRect();
  return { x: r.x, y: r.y, w: r.width, h: r.height };
};
/** 작은 화면보다 위에 보여야 하는 것들. */
const OVER =
  "header, .search.open, .panel, .band-stack > *, .offer, .said, .answer, .shortcuts-back, .marquee, .idle, [role=alert], main .menu";
/** 맨 앞에 둔 창 카드보다는 아래, 나머지 카드보다는 위. */
const MEMOS = "main article, main .group-head";

/** 다른 프로그램 창을 판에 넣고 꺼낸다(FR-74). 프로그램 창은 끄면 사라지므로 메모처럼 저장하지 않는다. */
export function useDocks({ v, today, say, raised }: { v: Day["view"]; today: boolean; say: (s: string) => void; raised?: object }) {
  const [docked, setDocked] = useState<Docked[]>([]);
  const [spots, setSpots] = useState<Record<string, Spot>>({});
  // 메모처럼 방금 넣거나 누른 것이 위로 온다. 메모를 누르면 다시 메모가 위다.
  const [front, setFront] = useState<string>();
  useEffect(() => {
    if (!front) return;
    const lower = (e: Event) => (e.target as Element).closest?.("main article") && setFront(undefined);
    addEventListener("pointerdown", lower, true);
    return () => removeEventListener("pointerdown", lower, true);
  }, [front]);
  // 찾기·알림으로 데려온 메모는 넣어 둔 창보다도 위다.
  useEffect(() => {
    if (raised) setFront(undefined);
  }, [raised]);
  const view = useRef(v);
  view.current = v;
  const tell = useRef(say);
  tell.current = say;
  useEffect(() => {
    const offs = [
      api.on<Docked[]>("docks", setDocked),
      api.on<string>("dock_said", (s) => tell.current(s)),
      api.on<{ id: string } & Point>("docked", (d) => {
        const { x, y, zoom } = view.current;
        const w = 320;
        const p = { x: (d.x / devicePixelRatio - x) / zoom - w / 2, y: (d.y / devicePixelRatio - y) / zoom - HEAD / 2, w };
        setSpots((s) => ({ ...s, [d.id]: p }));
        setFront(d.id);
        tell.current("판에 넣었어요 · 밖으로 끌면 원래대로 나와요");
      }),
    ];
    void Promise.all(offs).then(() => api.dock("list")).then(setDocked);
    return () => offs.forEach((o) => void o.then((f) => f()));
  }, []);
  useEffect(() => {
    void api.dock("open", { open: today });
  }, [today]);
  const docks: Dock[] = docked.map((d, i) => {
    const s = spots[d.id] ?? { x: (300 + i * 28 - v.x) / v.zoom, y: (120 + i * 28 - v.y) / v.zoom, w: 320 };
    return { ...d, box: { ...s, h: tall(s.w, d) } };
  });
  return { docks: today ? docks : [], place: (id: string, s: Spot) => setSpots((a) => ({ ...a, [id]: s })), any: docked.length > 0, front, raise: setFront };
}

/** 화면이 바뀔 때만 작은 화면의 자리를 다시 잰다. 넣은 창이 없으면 아무것도 돌지 않는다. */
function useSync(on: boolean) {
  useEffect(() => {
    if (!on) return;
    let sent = "";
    let frame = 0;
    let until = 0;
    function measure() {
      const cards = Array.from(document.querySelectorAll<HTMLElement>("main .dock"));
      const rects = (sel: string) => Array.from(document.querySelectorAll(sel)).map(rectOf).filter((r) => r.w && r.h);
      const over = rects(OVER);
      const memos = rects(MEMOS);
      const top = cards.find((c) => c.classList.contains("front"));
      const all = { x: 0, y: 0, w: innerWidth, h: innerHeight };
      const k = devicePixelRatio;
      const tiles: Record<string, number[][]> = {};
      cards.forEach((card, i) => {
        const b = rectOf(card.querySelector(".dock-view")!);
        if (b.w < 1 || b.h < 1) return;
        const x = Math.max(b.x, all.x), y = Math.max(b.y, all.y);
        const seen = { x, y, w: Math.min(b.x + b.w, all.w) - x, h: Math.min(b.y + b.h, all.h) - y };
        tiles[card.dataset.dock!] = uncovered(seen, [...over, ...(card === top ? [] : [...memos, ...cards.filter((c, j) => j > i || c === top).map(rectOf)])])
          .slice(0, 24)
          .map((p) => [p.x * k, p.y * k, p.w * k, p.h * k, (p.x - b.x) / b.w, (p.y - b.y) / b.h, p.w / b.w, p.h / b.h]);
      });
      const next = JSON.stringify(tiles);
      if (next === sent) return;
      sent = next;
      void api.dock("layout", { tiles });
    }
    function step() {
      frame = 0;
      measure();
      if (performance.now() < until) frame = requestAnimationFrame(step);
    }
    // 움직임(전환 효과)이 끝날 때까지 조금 더 따라간다.
    function wake() {
      until = performance.now() + 450;
      if (!frame) frame = requestAnimationFrame(step);
      // 자리 비움은 화면이 멈춰 있어도 바로 감춰야 한다.
      if (document.querySelector(".idle")) measure();
    }
    const seen = new MutationObserver(wake);
    seen.observe(document.body, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ["style", "class", "open", "data-selected"] });
    addEventListener("resize", wake);
    addEventListener("scroll", wake, true);
    wake();
    return () => {
      seen.disconnect();
      removeEventListener("resize", wake);
      removeEventListener("scroll", wake, true);
      cancelAnimationFrame(frame);
    };
  }, [on]);
}

export function Docks({ docks, any, zoom, place, front, raise }: {
  docks: Dock[];
  any: boolean;
  zoom: number;
  place: (id: string, s: Spot) => void;
  front?: string;
  raise: (id: string) => void;
}) {
  useSync(any);
  const [out, setOut] = useState<string>();
  function drag(e: React.PointerEvent<HTMLElement>, d: Dock, size: boolean) {
    if (e.button || document.body.classList.contains("panning") || (e.target as Element).closest("button")) return;
    e.stopPropagation();
    raise(d.id);
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    const from = { x: e.clientX, y: e.clientY };
    const { x, y, w } = d.box;
    const grab = Math.min(1, Math.max(0, (from.x - rectOf(el.closest(".dock")!).x) / (w * zoom)));
    let outside = false;
    let last = Promise.resolve<unknown>(undefined);
    let busy = false;
    const follow = () => {
      if (busy) return;
      busy = true;
      last = api.dock("follow", { id: d.id, grab }).finally(() => (busy = false));
    };
    const move = (p: PointerEvent) => {
      const dx = (p.clientX - from.x) / zoom, dy = (p.clientY - from.y) / zoom;
      if (size) return place(d.id, { x, y, w: Math.min(1600, Math.max(180, w + dx)) });
      const off = p.clientX < 0 || p.clientY < 0 || p.clientX >= innerWidth || p.clientY >= innerHeight;
      if (off) {
        if (!outside) setOut(d.id);
        outside = true;
        return follow();
      }
      if (outside) {
        outside = false;
        setOut(undefined);
        void last.then(() => api.dock("park", { id: d.id }));
      }
      place(d.id, { x: x + dx, y: y + dy, w });
    };
    const done = (p: PointerEvent) => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", done);
      el.removeEventListener("pointercancel", done);
      if (!outside) return;
      setOut(undefined);
      void last.then(() => api.dock(p.type === "pointerup" ? "release" : "park", { id: d.id, grab }));
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", done);
    el.addEventListener("pointercancel", done);
  }
  const home = (id: string) => void api.dock("home", { id });
  return (
    <>
      {docks.map((d) => (
        <section
          key={d.id}
          className={"dock" + (front === d.id ? " front" : "") + (out === d.id ? " out" : "")}
          data-dock={d.id}
          aria-label={"넣어 둔 창 " + d.title}
          style={{ left: d.box.x, top: d.box.y, width: d.box.w, height: d.box.h }}
          onPointerDown={(e) => drag(e, d, false)}
          onDoubleClick={(e) => {
            e.stopPropagation();
            home(d.id);
          }}
        >
          <div className="dock-head ui-label">
            <AppWindow />
            <span>{d.title}</span>
            <button aria-label="원래 자리로 꺼내기" title="원래 자리로 꺼내기 (두 번 누르기)" onClick={() => home(d.id)}>
              <ArrowUpRight />
            </button>
          </div>
          <div className="dock-view" />
          <i className="dock-size" onPointerDown={(e) => drag(e, d, true)} />
        </section>
      ))}
    </>
  );
}
