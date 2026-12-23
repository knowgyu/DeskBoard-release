import { api } from "../ipc";
import { planDays } from "../dates";
import type { Memo, Slot } from "../model";
import { slotsChanged } from "../signals";

const min = (t: string) => +t.slice(0, 2) * 60 + +t.slice(3, 5);
const hhmm = (n: number) => `${String(Math.floor(n / 60)).padStart(2, "0")}:${String(n % 60).padStart(2, "0")}`;
/** 시간표에서 from(분)부터 to(분)까지 30분 단위로 길이 len이 비어 있는 첫 시각. */
export function freeSlot(rows: { start: string; end: string }[], from: number, to: number, len = 60) {
  for (let t = Math.ceil(from / 30) * 30; t + len <= to; t += 30) {
    if (!rows.some((r) => min(r.start) < t + len && t < min(r.end))) return { start: hhmm(t), end: hhmm(t + len) };
  }
}

export async function addSlot(day: string, slot: Omit<Slot, "id" | "alert"> & { id?: string }) {
  const id = slot.id ?? crypto.randomUUID();
  await api.slots(day, [...(await api.slots(day)), { ...slot, id, alert: true }]);
  slotsChanged();
  return id;
}
export async function removeSlot(day: string, id: string) {
  await api.slots(day, (await api.slots(day)).filter((r) => r.id !== id));
  slotsChanged();
}

/** 오늘(지금 이후), 없으면 다음 일하는 날의 첫 빈 한 시간. open은 시간표에 보이는 [시작, 끝] 시. */
export async function nextFree(today: string, open: [number, number], now = new Date()) {
  const days = planDays(today);
  // 금·토요일에는 내일(주말)보다 월요일이 다음 일하는 날이다.
  const word = days.length > 2 ? "월요일" : "내일";
  const [from, to] = [open[0] * 60, open[1] * 60];
  const local = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, "0")}-${String(now.getDate()).padStart(2, "0")}`;
  const passed = local === today ? now.getHours() * 60 + now.getMinutes() : 24 * 60;
  for (const [day, after, when] of [[today, passed, "오늘"], [days.at(-1)!, 0, word]] as const) {
    const free = freeSlot(await api.slots(day), Math.max(after, from), to);
    if (free) return { day, when, ...free };
  }
  throw Error("오늘과 " + word + " 시간표에 빈 시간이 없어요");
}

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

/** 30분 한 칸의 높이(px). 시간표에서 Ctrl+휠로 바꾼다. */
const rowOf = (grid: Element) =>
  parseFloat(getComputedStyle(grid).getPropertyValue("--row")) || 28;
/** 끌고 있는 메모가 시간표 위인지. memo를 주면 그 칸에 일정으로 놓는다. */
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
