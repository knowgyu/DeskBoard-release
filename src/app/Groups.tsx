import { useLayoutEffect, useRef, useState } from "react";
import { ChevronDown, ChevronRight, X } from "lucide-react";
import type { Group, Memo } from "../model";

type Box = { x: number; y: number; w: number; h: number };
const PAD = 16;
const HEAD = 30;

/** 묶음 틀: 같은 묶음 메모들을 감싸는 옅은 바탕과 테두리, 위쪽에 이름표. 판 좌표로 그린다. */
export function Frames({
  groups,
  memos,
  drawn,
  past,
  rename,
  ungroup,
  fold,
}: {
  groups: Group[];
  memos: Memo[];
  drawn: Memo[];
  past: boolean;
  rename: (id: string, title: string) => void;
  fold: (id: string) => void;
  ungroup: (id: string) => void;
}) {
  const host = useRef<HTMLDivElement>(null);
  const [boxes, setBoxes] = useState<Record<string, Box>>({});
  const [naming, setNaming] = useState<string>();
  const members = memos.filter((m) => m.group && !m.torn);
  const counts = new Map<string, number>();
  for (const m of members)
    counts.set(m.group!, (counts.get(m.group!) ?? 0) + 1);
  const key = drawn
    .filter((m) => m.group)
    .map((m) => m.id)
    .join("|");

  useLayoutEffect(() => {
    const layer = host.current?.parentElement;
    if (!layer || !members.length) return;
    function nodes() {
      return new Map(
        Array.from(
          layer!.querySelectorAll<HTMLElement>("article[data-id]"),
          (n) => [n.dataset.id, n],
        ),
      );
    }
    function measure() {
      const drawn = nodes();
      const next: Record<string, Box> = {};
      for (const m of members) {
        const n = drawn.get(m.id);
        const r = {
          x: m.x,
          y: m.y,
          w: n?.offsetWidth ?? m.w,
          h: n?.offsetHeight ?? m.h ?? 172,
        };
        const b = next[m.group!];
        next[m.group!] = b
          ? {
              x: Math.min(b.x, r.x),
              y: Math.min(b.y, r.y),
              w: Math.max(b.x + b.w, r.x + r.w) - Math.min(b.x, r.x),
              h: Math.max(b.y + b.h, r.y + r.h) - Math.min(b.y, r.y),
            }
          : r;
      }
      setBoxes((old) =>
        JSON.stringify(old) === JSON.stringify(next) ? old : next,
      );
    }
    measure();
    // 편집으로 메모 높이가 바뀌어도 틀이 따라간다.
    const watch = new ResizeObserver(measure);
    const articles = nodes();
    for (const m of members) {
      const n = articles.get(m.id);
      if (n) watch.observe(n);
    }
    return () => watch.disconnect();
  }, [key, groups, memos]);

  return (
    <div ref={host} className="frames">
      {groups.map((g) => {
        const b = boxes[g.id];
        if (!b || !counts.has(g.id)) return null;
        return (
          <section
            key={g.id}
            className="group-frame"
            data-group={g.id}
            data-color={g.color}
            style={{
              left: b.x - PAD,
              top: b.y - PAD - HEAD,
              width: g.collapsed ? 240 : b.w + PAD * 2,
              height: g.collapsed ? HEAD : b.h + PAD * 2 + HEAD,
            }}
          >
            <div className="group-head ui-small">
              <button
                aria-label={g.collapsed ? "묶음 펼치기" : "묶음 접기"}
                aria-expanded={!g.collapsed}
                onDoubleClick={(e) => e.stopPropagation()}
                onClick={() => fold(g.id)}
              >
                {g.collapsed ? (
                  <ChevronRight size={14} />
                ) : (
                  <ChevronDown size={14} />
                )}
              </button>
              {naming === g.id ? (
                <input
                  autoFocus
                  defaultValue={g.title}
                  maxLength={60}
                  onPointerDown={(e) => e.stopPropagation()}
                  onBlur={(e) => {
                    setNaming(undefined);
                    rename(g.id, e.currentTarget.value.trim() || "묶음");
                  }}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") e.currentTarget.blur();
                    if (e.key === "Escape") setNaming(undefined);
                    e.stopPropagation();
                  }}
                />
              ) : (
                <b
                  title={past ? undefined : "두 번 눌러 이름 바꾸기"}
                  onDoubleClick={(e) => {
                    e.stopPropagation();
                    if (!past) setNaming(g.id);
                  }}
                >
                  {g.title}
                </b>
              )}
              {g.collapsed && <span>{counts.get(g.id)}개</span>}
              {!past && !g.collapsed && (
                <button
                  className="group-off"
                  aria-label="묶음 풀기"
                  title="묶음 풀기 (Ctrl+Shift+G)"
                  onClick={() => ungroup(g.id)}
                >
                  <X size={12} />
                </button>
              )}
            </div>
          </section>
        );
      })}
    </div>
  );
}
