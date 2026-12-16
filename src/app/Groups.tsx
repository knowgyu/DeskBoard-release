import { useLayoutEffect, useRef, useState } from "react";
import { X } from "lucide-react";
import type { Group, Memo } from "../model";

type Box = { x: number; y: number; w: number; h: number };
const PAD = 16;
const HEAD = 30;

/** 묶음 틀: 같은 묶음 메모들을 감싸는 옅은 바탕과 테두리, 위쪽에 이름표. 판 좌표로 그린다. */
export function Frames({
  groups,
  memos,
  past,
  rename,
  ungroup,
}: {
  groups: Group[];
  memos: Memo[];
  past: boolean;
  rename: (id: string, title: string) => void;
  ungroup: (id: string) => void;
}) {
  const host = useRef<HTMLDivElement>(null);
  const [boxes, setBoxes] = useState<Record<string, Box>>({});
  const [naming, setNaming] = useState<string>();
  const members = memos.filter((m) => m.group && !m.torn);
  const key = members.map((m) => m.id + m.group + m.x + "," + m.y + "," + m.w + "," + m.h).join("|");

  useLayoutEffect(() => {
    const layer = host.current?.parentElement;
    if (!layer) return;
    function measure() {
      const next: Record<string, Box> = {};
      for (const m of members) {
        const n = layer!.querySelector<HTMLElement>(`article[data-id="${m.id}"]`);
        if (!n) continue;
        const r = { x: m.x, y: m.y, w: n.offsetWidth, h: n.offsetHeight };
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
      setBoxes((old) => (JSON.stringify(old) === JSON.stringify(next) ? old : next));
    }
    measure();
    // 편집으로 메모 높이가 바뀌어도 틀이 따라간다.
    const watch = new ResizeObserver(measure);
    for (const m of members) {
      const n = layer.querySelector(`article[data-id="${m.id}"]`);
      if (n) watch.observe(n);
    }
    return () => watch.disconnect();
  }, [key]);

  return (
    <div ref={host} className="frames">
      {groups.map((g) => {
        const b = boxes[g.id];
        if (!b) return null;
        return (
          <section
            key={g.id}
            className="group-frame"
            data-group={g.id}
            data-color={g.color}
            style={{
              left: b.x - PAD,
              top: b.y - PAD - HEAD,
              width: b.w + PAD * 2,
              height: b.h + PAD * 2 + HEAD,
            }}
          >
            <div className="group-head ui-small">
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
              {!past && (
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
