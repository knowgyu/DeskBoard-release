import { useEffect, useRef, useState } from "react";
import { duration } from "./motion";
import { dayText, inText, planDays } from "./dates";
import { Clock, Bell, BellOff, X, ChevronUp, ChevronDown } from "lucide-react";
import { api } from "../ipc";
import type { Day, Memo, Slot } from "../model";
import { Resizer, useWidth } from "./Resizer";
/** 30분 한 칸의 높이(px). 시간표에서 Ctrl+휠로 바꾼다. */
const rowOf = (grid: Element) =>
  parseFloat(getComputedStyle(grid).getPropertyValue("--row")) || 28;
export const hh = (min: number) =>
  String(Math.floor(min / 60)).padStart(2, "0") +
  ":" +
  String(min % 60).padStart(2, "0");
const minutes = (s: string) => Number(s.slice(0, 2)) * 60 + Number(s.slice(3));
/** 메모 첫 줄에서 Markdown 기호(#, - [ ], 1. 등)를 뺀 일정 제목. */
export function titleOf(md: string) {
  // 표 줄은 칸만 남긴다. 빈 줄과 표의 구분선은 건너뛴다.
  const cells = (l: string) =>
    /^\s*\|/.test(l) ? l.split(/(?<!\\)\|/).map((c) => c.trim()).filter((c) => c && !/^:?-+:?$/.test(c)).join(" · ") : l;
  const line = md.split("\n").map(cells).find((l) => l.trim()) ?? "";
  return line
    .trim()
    .replace(/^#{1,6}\s+/, "")
    .replace(/^>\s*/, "")
    .replace(/^([-*+]|\d+\.)\s+/, "")
    .replace(/^\[[ xX]\]\s*/, "")
    .replace(/[*_~`]/g, "")
    .slice(0, 80);
}
/** 겹치는 일정은 나란히 놓는다: 일정마다 [몇 번째 줄, 그 묶음의 줄 수]. */
export function lanes(rows: { id: string; start: string; end: string }[]) {
  const sorted = [...rows].sort(
    (a, b) => minutes(a.start) - minutes(b.start) || minutes(b.end) - minutes(a.end),
  );
  const out = new Map<string, [number, number]>();
  let group: { id: string; lane: number }[] = [],
    ends: number[] = [],
    groupEnd = -1;
  const close = () => {
    const n = Math.max(1, ends.length);
    for (const g of group) out.set(g.id, [g.lane, n]);
    group = [];
    ends = [];
  };
  for (const r of sorted) {
    const a = minutes(r.start),
      z = minutes(r.end);
    if (a >= groupEnd) close();
    let lane = ends.findIndex((e) => e <= a);
    if (lane < 0) lane = ends.push(z) - 1;
    else ends[lane] = z;
    group.push({ id: r.id, lane });
    groupEnd = Math.max(a >= groupEnd ? z : groupEnd, z);
  }
  close();
  return out;
}
export function dropTime(x: number, y: number, memo?: Memo) {
  const grid = document.querySelector<HTMLElement>(".hours");
  if (!grid) return false;
  const r = grid.getBoundingClientRect();
  const active =
    x >= r.left &&
    x < r.right &&
    y >= Math.max(104, r.top) &&
    y < Math.min(innerHeight - 80, r.bottom);
  const index = Math.floor((y - r.top) / rowOf(grid));
  grid.querySelectorAll(".over").forEach((n) => n.classList.remove("over"));
  if (!active) return false;
  if (!memo) grid.querySelectorAll(".tick")[index]?.classList.add("over");
  else
    grid.dispatchEvent(new CustomEvent("addslot", { detail: { index, memo } }));
  return true;
}
export function Schedule({
  day,
  focus,
  start = 7,
  end = 19,
}: {
  day: Day;
  focus: (id: string) => void;
  start?: number;
  end?: number;
}) {
  // 접힘 상태는 다시 켜도 남는다. 처음에는 창이 좁으면 접는다.
  const [open, setOpen] = useState(() => {
    const saved = localStorage.getItem("open:schedule");
    return saved ? saved === "1" : innerWidth >= 720;
  });
  // 접을 때는 머리줄만 남을 때까지 본문을 걷은 뒤 접힌 모양으로 바꾼다(#12).
  const [closing, setClosing] = useState(false);
  const fold = useRef<number>();
  const toggle = (on: boolean) => {
    localStorage.setItem("open:schedule", on ? "1" : "0");
    clearTimeout(fold.current);
    const ms = duration();
    if (on || !ms) {
      setClosing(false);
      setOpen(on);
      return;
    }
    setClosing(true);
    fold.current = window.setTimeout(() => {
      setClosing(false);
      setOpen(false);
    }, ms);
  };
  // 0 오늘, 1 내일, 2 월요일(금·토요일에만).
  const [pick, tab] = useState(0);
  const days = planDays(day.today);
  const d = days[pick] ?? day.today;
  const tomorrow = d !== day.today;
  const [slots, set] = useState<Slot[]>([]);
  const [now, clock] = useState(new Date());
  const [edit, input] = useState("");
  const width = useWidth("schedule", 224, 180, 480);
  const [row, setRow] = useState(() => {
    const n = Number(localStorage.getItem("row:schedule"));
    return n >= 20 && n <= 64 ? n : 28;
  });
  const [ghost, setGhost] = useState<[number, number] | null>(null);
  function grow(n: number) {
    const v = Math.min(64, Math.max(20, Math.round(n)));
    setRow(v);
    localStorage.setItem("row:schedule", String(v));
  }
  const lo = start * 60,
    hi = end * 60;
  // 화면에서 바꾼 뒤에 출발한 다시 읽기만 받아들인다. 알림 처리(slots_changed) 뒤의 읽기가
  // 빈 일정 지우기보다 늦게 도착하면 지운 일정이 되살아나고, 다음 저장 때 파일에도 다시 쓰였다(#7).
  const edits = useRef(0);
  const missed = useRef(false);
  function save(rows: Slot[]) {
    set(rows);
    const n = ++edits.current;
    api.slots(d, rows).then(() => {
      if (missed.current && n === edits.current) {
        missed.current = false;
        window.dispatchEvent(new Event("deskboard:slots"));
      }
    });
  }
  function change(id: string, patch: Partial<Slot>, write = true) {
    const rows = slots.map((b) => (b.id === id ? { ...b, ...patch } : b));
    if (write) save(rows);
    else set(rows);
  }
  function remove(id: string) {
    save(slots.filter((b) => b.id !== id));
  }
  function add(index: number, m?: Memo, until = index) {
    const t = lo + index * 30;
    const b: Slot = {
      id: crypto.randomUUID(),
      start: hh(t),
      end: hh(lo + (Math.max(index, until) + 1) * 30),
      title: m ? titleOf(m.md) : "",
      memo: m?.id ?? null,
      alert: true,
    };
    save([...slots, b]);
    if (!m) input(b.id);
  }
  useEffect(() => {
    let active = true;
    const load = () => {
      const n = edits.current;
      return api.slots(d).then((v) => {
        if (!active) return;
        if (n !== edits.current) missed.current = true;
        else set(v);
      });
    };
    load();
    const off = api.on("slots_changed", load);
    window.addEventListener("deskboard:slots", load);
    return () => {
      active = false;
      off.then((f) => f());
      window.removeEventListener("deskboard:slots", load);
    };
  }, [d]);
  useEffect(() => {
    const p = api.on<number>("clock", (n) => clock(new Date(n * 1000)));
    const resize = () => {
      if (innerWidth < 720) setOpen(false);
    };
    addEventListener("resize", resize);
    return () => {
      p.then((f) => f());
      removeEventListener("resize", resize);
    };
  }, []);
  useEffect(() => {
    const grid = document.querySelector(".hours");
    const drop = (e: Event) => {
      const { index, memo } = (e as CustomEvent).detail;
      add(index, memo);
    };
    grid?.addEventListener("addslot", drop);
    return () => grid?.removeEventListener("addslot", drop);
  });
  function drag(e: React.PointerEvent<HTMLDivElement>, b: Slot) {
    if ((e.target as Element).closest("button,input")) return;
    const y = e.clientY,
      el = e.currentTarget;
    const size = (e.target as Element).matches("i");
    const a = minutes(b.start),
      z = minutes(b.end);
    el.setPointerCapture(e.pointerId);
    const move = (p: PointerEvent) => {
      const dy = Math.round((p.clientY - y) / row) * 30;
      const t = Math.max(lo - a, Math.min(hi - z, dy));
      return size
        ? { end: hh(Math.min(hi, Math.max(a + 30, z + dy))) }
        : { start: hh(a + t), end: hh(z + t) };
    };
    el.onpointermove = (p) => change(b.id, move(p), false);
    el.onpointerup = (p) => {
      el.onpointermove = null;
      if (Math.abs(p.clientY - y) < 4) {
        if (b.memo) focus(b.memo);
        else input(b.id);
      } else change(b.id, { ...move(p), fired: false, missed: false, snooze: null });
    };
  }
  /** 빈 칸을 누른 채 위아래로 끌면 그 길이만큼 일정을 만든다. 그냥 누르기만 하면 아무 일도 없다(더블클릭은 30분 일정). */
  function sweep(e: React.PointerEvent<HTMLDivElement>) {
    if (e.button || !(e.target as Element).classList.contains("tick")) return;
    const grid = e.currentTarget;
    const top = grid.getBoundingClientRect().top;
    const count = (hi - lo) / 30;
    const at = (y: number) =>
      Math.min(count - 1, Math.max(0, Math.floor((y - top) / row)));
    const a = at(e.clientY);
    let b = a,
      moved = false;
    if (e.isTrusted) grid.setPointerCapture(e.pointerId);
    grid.onpointermove = (p) => {
      const n = at(p.clientY);
      if (n === b && !moved) return;
      moved = true;
      b = n;
      setGhost([Math.min(a, b), Math.max(a, b)]);
    };
    grid.onpointerup = () => {
      grid.onpointermove = grid.onpointerup = null;
      setGhost(null);
      if (moved) add(Math.min(a, b), undefined, Math.max(a, b));
    };
  }
  // 자정부터 하루 경계까지는 아직 "오늘"이 어제 날짜라, 시각을 24시 넘게 센다.
  const late = new Date(+now - now.getTimezoneOffset() * 60000).toISOString().slice(0, 10) > day.today;
  const current = now.getHours() * 60 + now.getMinutes() + (late ? 1440 : 0);
  const next = tomorrow
    ? undefined
    : slots
        .filter((b) => b.title && minutes(b.end) > current)
        .sort((a, b) => minutes(a.start) - minutes(b.start))[0];
  // 현재 시각 표시에 반쯤 가리는 시각 글자는 아예 비운다.
  const covered = (i: number) => {
    const off = ((current - lo) * row) / 30 - i * row;
    return !tomorrow && current < hi && off > -10 && off < 27;
  };
  // 지금 시각이 화면 밖이면 보이게 스크롤한다. 펴거나 "오늘"을 누를 때는 바로, 시간이 흐를 때는
  // 10분 동안 시간표를 만지지 않았을 때만 한다. 다른 시간을 보는 중에 끌려가지 않게.
  const panel = useRef<HTMLElement>(null);
  const touched = useRef(0);
  const shown = useRef("");
  useEffect(() => {
    const el = panel.current;
    const line = el?.querySelector<HTMLElement>(".now");
    const view = [open, d, lo, hi].join();
    const fresh = shown.current !== view;
    shown.current = view;
    if (!el || !line || edit || (!fresh && Date.now() - touched.current < 600000)) return;
    const box = el.getBoundingClientRect();
    const y = line.getBoundingClientRect().top - box.top;
    if (y < 60 || y > el.clientHeight - 40) el.scrollTop += y - el.clientHeight / 3;
  }, [open, d, lo, hi, current]);
  const named = slots.filter((b) => b.title).length;
  const brief = tomorrow
    ? named ? "일정 " + named + "개" : "일정이 없어요"
    : !next
      ? named ? "남은 일정이 없어요" : "일정이 없어요"
      : minutes(next.start) <= current
        ? "지금 · " + next.title + " (" + next.end + "까지)"
        : "다음 · " + next.start + " " + next.title + " (" + inText(minutes(next.start) - current) + ")";
  return (
    <aside
      ref={panel}
      onPointerDownCapture={() => (touched.current = Date.now())}
      onWheelCapture={() => (touched.current = Date.now())}
      className={"panel schedule ui-small " + (open ? "" : "mini") + (closing ? " closing" : "")}
      style={
        open
          ? ({ width: width.width, "--row": row + "px" } as React.CSSProperties)
          : undefined
      }
      onWheel={(e) => {
        if (!open || !e.ctrlKey) return;
        e.stopPropagation();
        grow(row - Math.sign(e.deltaY) * 4);
      }}
    >
      {open && <Resizer side="left" width={width} />}
      {open ? (
        <div className="row">
          <Clock className="lead" />
          {days.map((x, i) => (
            <button key={x} aria-pressed={x === d} onClick={() => tab(i)}>
              {["오늘", "내일", "월요일"][i]}
            </button>
          ))}
          <button className="fold" aria-label="시간표 접기" title="접기" onClick={() => toggle(false)}>
            <ChevronUp />
          </button>
        </div>
      ) : (
        // 접으면 머리줄만 남는다. 다음 일정이 있으면 함께 보인다.
        <button className="folded" aria-label="시간표 펴기" onClick={() => toggle(true)}>
          <Clock />
          <span>{next ? next.start + " " + next.title : "시간표"}</span>
          <ChevronDown />
        </button>
      )}
      {open && (
        <div className="day">
          <b className="ui-title">{dayText(d)}</b>
          <span title={brief}>{brief}</span>
          {!slots.length && <small>빈 칸을 두 번 누르거나 메모를 끌어다 놓으면 일정이 돼요</small>}
        </div>
      )}
      {open && (
        // 누르면 칸 묶음 전체가 포인터를 잡으므로(끌기), 더블클릭도 묶음에 온다. 그래서 여기서 칸을 고른다(#5).
        <div
          className="hours"
          onPointerDown={sweep}
          onDoubleClick={(e) => {
            const t = e.target as Element;
            if (t.closest(".slot")) return;
            const top = e.currentTarget.getBoundingClientRect().top;
            const i = t.classList.contains("tick")
              ? [...e.currentTarget.querySelectorAll(".tick")].indexOf(t)
              : Math.floor((e.clientY - top) / row);
            if (i >= 0 && i < (hi - lo) / 30) add(i);
          }}
        >
          {Array.from({ length: (hi - lo) / 30 }, (_, i) => (
            <div key={i} className="tick">
              {i % 2 || covered(i) ? "" : start + i / 2 + "시"}
            </div>
          ))}
          {!tomorrow && current > lo && (
            <div className="past" style={{ height: ((Math.min(current, hi) - lo) * row) / 30 }} />
          )}
          {(() => {
            const lane = lanes(slots);
            return slots.map((b) => {
            const m = day.memos.find((m) => m.id === b.memo);
            const color = m?.color ?? "blue";
            const a = minutes(b.start),
              z = minutes(b.end);
            if (z <= lo || a >= hi) return null;
            const [n, of] = lane.get(b.id) ?? [0, 1];
            return (
              <div
                key={b.id}
                data-slot={b.id}
                tabIndex={0}
                className="slot ui-label"
                onPointerDown={(e) => drag(e, b)}
                onKeyDown={(e) => {
                  if (
                    edit !== b.id &&
                    (e.key === "Delete" || e.key === "Backspace")
                  ) {
                    e.stopPropagation();
                    remove(b.id);
                  }
                }}
                style={{
                  left: "calc(50px + (100% - 50px) * " + n / of + ")",
                  right: "auto",
                  width: "calc((100% - 50px) / " + of + " - 2px)",
                  background: "var(--memo-" + color + ")",
                  color: "var(--memo-" + color + "-ink)",
                  top: ((Math.max(a, lo) - lo) * row) / 30,
                  height: ((Math.min(z, hi) - Math.max(a, lo)) * row) / 30,
                }}
              >
                {edit === b.id ? (
                  <input
                    autoFocus
                    value={b.title}
                    onBlur={() => {
                      input("");
                      // 제목 없이 끝낸 일정은 남기지 않는다.
                      if (!b.title.trim()) remove(b.id);
                      else save(slots);
                    }}
                    onKeyDown={(e) => {
                      // Esc도 편집을 끝낸다. 제목이 없으면 일정이 사라진다(#7).
                      if (e.key === "Enter" || e.key === "Escape") e.currentTarget.blur();
                    }}
                    onChange={(e) => change(b.id, { title: e.target.value })}
                  />
                ) : (
                  <span title={b.title + " · " + b.start + "–" + b.end}>
                    {z - a <= 30 && <small className="at">{b.start}</small>}
                    {b.title}
                    {z - a > 30 && (
                      <small>
                        {b.start}–{b.end}
                        {b.alert && <Bell size={10} />}
                      </small>
                    )}
                  </span>
                )}
                {/* 버튼은 마우스를 올릴 때만 제목 위에 뜬다(제목이 잘리지 않게). */}
                <div className="tools">
                  <button
                    aria-label="일정 알림"
                    aria-pressed={b.alert}
                    onClick={() => change(b.id, { alert: !b.alert })}
                  >
                    {b.alert ? <Bell /> : <BellOff />}
                  </button>
                  <button
                    className="remove"
                    aria-label="일정 지우기"
                    onClick={() => remove(b.id)}
                  >
                    <X />
                  </button>
                </div>
                <i />
              </div>
            );
          });
          })()}
          {ghost && (
            <div
              className="slot ghost ui-label"
              style={{ top: ghost[0] * row, height: (ghost[1] - ghost[0] + 1) * row }}
            >
              <span>
                {hh(lo + ghost[0] * 30)} – {hh(lo + (ghost[1] + 1) * 30)}
              </span>
            </div>
          )}
          {!tomorrow && current >= lo && current < hi && (
            <div className="now" style={{ top: ((current - lo) * row) / 30 }}>
              <b>{hh(current)}</b>
            </div>
          )}
        </div>
      )}
    </aside>
  );
}
