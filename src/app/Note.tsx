import { Idle } from "./Idle";
import { createRoot } from "react-dom/client";
import { useState, useEffect } from "react";
import { Pin, Minus, X, Lock, LockOpen } from "lucide-react";
import { api } from "../ipc";
import { Blocks, Link, textOf, toggle, markdown } from "../memo/render";
import { Entry } from "../editor/Entry";
import type { Memo } from "../model";
import "pretendard/dist/web/variable/pretendardvariable.css";
import "../../design/tokens.css";
import "../styles/note.css";
import "./theme";
function Note() {
  const [memo, set] = useState<Memo>();
  const [images, setImages] = useState<Record<string, string>>({});
  // 꺼낸 메모도 본문을 더블클릭하면 고친다. 창이 포커스를 잃거나 Esc면 끝낸다(#7).
  const [editing, edit] = useState<number>();
  useEffect(() => {
    if (!editing) return;
    const stop = () => edit(undefined);
    const key = (e: KeyboardEvent) => e.key === "Escape" && stop();
    addEventListener("blur", stop);
    addEventListener("keydown", key);
    return () => {
      removeEventListener("blur", stop);
      removeEventListener("keydown", key);
    };
  }, [editing]);
  useEffect(() => {
    api.note().then(set);
    const a = api.on<{ memo: string }>("alarm", (e) => {
      if ("#" + e.memo === location.hash) {
        const n = document.querySelector("section");
        n?.classList.add("ringing");
        setTimeout(() => n?.classList.remove("ringing"), 10000);
      }
    });
    const p = api.on<Memo>("memo_changed", (v) => {
      if ("#" + v.id === location.hash) set(v);
    });
    return () => {
      p.then((off) => off());
      a.then((f) => f());
    };
  }, []);
  useEffect(() => {
    if (!memo) return;
    for (const b of memo.blocks) {
      const u = b.props?.url;
      if (b.type === "image" && u?.startsWith("../images/"))
        api
          .image(memo.id, u)
          .then((src) => setImages((v) => ({ ...v, [u]: src })));
    }
  }, [memo]);
  useEffect(() => {
    // Torn-out windows can be resized; keep the new size as the memo's size.
    let t: number | undefined;
    const keep = () => {
      clearTimeout(t);
      t = window.setTimeout(() => {
        if (!memo || memo.editLock || memo.torn?.collapsed || innerHeight < 64) return;
        const w = Math.round(innerWidth),
          h = Math.round(innerHeight);
        if (w !== memo.w || h !== memo.h) api.layout([{ id: memo.id, w, h }]);
      }, 400);
    };
    addEventListener("resize", keep);
    return () => {
      clearTimeout(t);
      removeEventListener("resize", keep);
    };
  }, [memo]);
  if (!memo) return null;
  const m = memo;
  const fold = m.torn?.collapsed;
  const handle = (e: React.PointerEvent<HTMLDivElement>) => {
    if (m.editLock || e.button !== 0 || (e.target as Element).closest("button")) return;
    const el = e.currentTarget,
      x = e.clientX,
      y = e.clientY;
    el.setPointerCapture(e.pointerId);
    let moved = false;
    el.onpointermove = (p) => {
      if (!moved && Math.hypot(p.clientX - x, p.clientY - y) < 4) return;
      moved = true;
      api.drag(m.id, "move", p.clientX, p.clientY, x, y);
    };
    el.onpointerup = (p) => {
      el.onpointermove = null;
      if (moved) api.drag(m.id, "release", p.clientX, p.clientY, x, y);
    };
    el.onlostpointercapture = () => {
      el.onpointermove = null;
    };
  };
  return (
    <section
      style={{
        background: "var(--memo-" + m.color + ")",
        color: "var(--memo-" + m.color + "-ink)",
      }}
    >
      <div
        className="handle memo-meta"
        title={m.editLock ? "편집하려면 잠금을 풀어 주세요" : undefined}
        onPointerDown={handle}
        onDoubleClick={() => !m.editLock && api.drag(m.id, "fold")}
      >
        <Pin size={14} />
        <span>{textOf(m.blocks).split("\n").find((l) => l.trim()) ?? m.file?.name ?? ""}</span>
        <button title={m.locked ? "AI 제외 풀기" : "AI에 보내지 않기"}
          aria-pressed={m.locked}
          onClick={() => {
            if (!m.locked) return api.layout([{ id: m.id, locked: true }]);
            if (m.lockedBy === "auto" && !window.confirm("민감한 정보가 있을 수 있어요. 이 메모를 AI에 보내도 될까요?")) return;
            api.releaseSensitive(m.id).catch(() => window.alert("메모를 다시 연 뒤 확인해 주세요."));
          }}>
          {m.lockedBy === "auto" ? "자동 제외" : m.locked ? "AI 제외" : "AI"}
        </button>
        <button title={m.editLock ? "편집하려면 잠금을 풀어 주세요" : "편집 잠금"}
          aria-label="편집 잠금" aria-pressed={!!m.editLock}
          onClick={() => { edit(undefined); api.layout([{ id: m.id, editLock: !m.editLock }]); }}>
          {m.editLock ? <Lock size={14} /> : <LockOpen size={14} />}
        </button>
        <button disabled={m.editLock} aria-label="접기" title="접기" onClick={() => api.drag(m.id, "fold")}>
          <Minus size={14} />
        </button>
        <button disabled={m.editLock} aria-label="판으로" onClick={() => api.drag(m.id, "dock")}>
          <X size={14} />
        </button>
      </div>
      {!fold && (
        <div
          className={"memo-body" + (editing ? " edit" : "")}
          onDoubleClick={() => {
            if (!m.editLock && m.kind === "text" && !editing) edit(performance.now());
          }}
        >
          {editing && !m.editLock ? (
            <Entry memo={m} start={editing} changed={set} />
          ) : m.kind === "link" && m.url ? (
            <Link href={m.url}>{m.url}</Link>
          ) : (
          <Blocks
            blocks={m.blocks}
            images={images}
            check={(id) => {
              if (m.editLock) return;
              const b = toggle(m.blocks, id);
              api.save(m, b, markdown(b, m.md)).then(set);
            }}
          />
          )}
        </div>
      )}
    </section>
  );
}
createRoot(document.querySelector("#root")!).render(
  <>
    <Note />
    <Idle />
  </>,
);
new PerformanceObserver((list) => {
  for (const e of list.getEntries())
    if (e.name === "first-contentful-paint")
      api.metric("paint", performance.timeOrigin + e.startTime);
}).observe({ type: "paint", buffered: true });
