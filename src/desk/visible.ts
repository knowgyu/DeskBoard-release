import { useEffect, useRef } from "react";
import { api } from "../ipc";
import type { Desk } from "./desk";
import { sync } from "./load";

/** 화면 근처 메모만 그리고, 그 메모의 글만 그때 읽는다. edges는 화면 밖에 메모가 있는 쪽. */
export function useVisible({ day, set, past, editing, v, z }: Desk) {
  const pending = useRef(new Set<string>());
  const edges = new Set<string>();
  const folded = new Set(day?.groups?.filter((g) => g.collapsed).map((g) => g.id));
  const nearby = (day?.memos ?? []).filter((m) => {
    if ((m.torn && !past) || (m.group && folded.has(m.group))) return false;
    const x = m.x * z + v.x;
    const y = m.y * z + v.y;
    const w = m.w * z;
    const h = (m.h ?? 172) * z;
    if (x + w < 0) edges.add("left");
    if (x > innerWidth) edges.add("right");
    if (y + h < 48) edges.add("top");
    if (y > innerHeight) edges.add("bottom");
    return (
      m.id === editing?.id ||
      (x + w >= -innerWidth && x <= innerWidth * 2 && y + h >= -innerHeight && y <= innerHeight * 2)
    );
  });
  useEffect(() => {
    if (!day) return;
    const ids = nearby.filter((m) => !m.blocks && !pending.current.has(m.id)).map((m) => m.id);
    if (!ids.length) return;
    ids.forEach((id) => pending.current.add(id));
    void api
      .bodies(day.day, ids)
      .then(async (rows) => {
        await sync(rows, day.day === day.today);
        const map = new Map(rows.map((m) => [m.id, m]));
        set((d) =>
          d?.day === day.day
            ? { ...d, memos: d.memos.map((m) => (!m.blocks && map.has(m.id) ? { ...map.get(m.id)!, ...m } : m)) }
            : d,
        );
      })
      .finally(() => ids.forEach((id) => pending.current.delete(id)));
  });
  return { visible: nearby.filter((m) => m.blocks), edges, folded };
}
