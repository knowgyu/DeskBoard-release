import { useEffect, useRef } from "react";
import type { Day } from "../model";
import type { Desk } from "./desk";

/** 위쪽 띠가 뜰 때 메모 제목을 덮으면 판을 그만큼 내리고, 띠가 사라지면 되돌린다.
 *  그 사이 판을 움직였으면 되돌리지 않는다. 끌거나 쓰는 중에는 건드리지 않는다. */
export function useLift(desk: Desk, shown: boolean) {
  const bands = useRef<HTMLDivElement>(null);
  const lifted = useRef<{ from: Day["view"]; to: Day["view"] }>();
  const busy = useRef(false);
  busy.current = !!desk.editing;
  useEffect(() => {
    const el = bands.current;
    if (!el) return;
    let down = false;
    const press = (e: Event) => (down = e.type === "pointerdown");
    const names = ["pointerdown", "pointerup", "pointercancel"];
    names.forEach((n) => addEventListener(n, press, true));
    const seen = new ResizeObserver(() => {
      const d = desk.latest.current;
      if (!d || down || busy.current || el.querySelector(".band-list")) return;
      const r = el.getBoundingClientRect();
      const { x, y, zoom } = d.view;
      if (!r.height) {
        const l = lifted.current;
        lifted.current = undefined;
        if (l && l.to.x === x && l.to.y === y && l.to.zoom === zoom) desk.view(l.from);
        return;
      }
      const tops = d.memos
        .filter((m) => !m.torn && x + m.x * zoom < r.right && x + (m.x + m.w) * zoom > r.left)
        .map((m) => y + m.y * zoom)
        .filter((top) => top >= r.top - 24 && top < r.bottom + 12);
      if (!tops.length) return;
      const to = { x, y: y + r.bottom + 12 - Math.min(...tops), zoom };
      lifted.current = { from: lifted.current?.from ?? d.view, to };
      desk.view(to);
    });
    seen.observe(el);
    return () => {
      seen.disconnect();
      names.forEach((n) => removeEventListener(n, press, true));
    };
  }, [shown]);
  return bands;
}
