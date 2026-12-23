// FR-70: 메모 글에서 날짜·시각·마감·목록을 찾아 "다음에 할 일"을 제안한다.
// AI를 쓰지 않는다. 기기 안에서만 돈다.
import { planDays } from "../dates";
import { times } from "./time";

export type When = { day: string; min?: number; deadline: boolean };
type Found = When & { from: number; to: number; end?: number };

export type Offer =
  | { kind: "alarm"; key: string; label: string; at: Date }
  | { kind: "slot"; key: string; label: string; day: string; start: string; end: string }
  | { kind: "list"; key: string; label: string; md: string };

const WEEK = "일월화수목금토";
const hh = (n: number) =>
  `${String(Math.floor(n / 60)).padStart(2, "0")}:${String(n % 60).padStart(2, "0")}`;

function shift(day: string, n: number) {
  const d = new Date(day + "T00:00:00Z");
  d.setUTCDate(d.getUTCDate() + n);
  return d.toISOString().slice(0, 10);
}
const dow = (day: string) => new Date(day + "T00:00:00Z").getUTCDay();

/** 이번 해(또는 이미 지났으면 다음 해)의 월·일. */
function monthDay(today: string, m: number, d: number) {
  if (m < 1 || m > 12 || d < 1 || d > 31) return null;
  let y = Number(today.slice(0, 4));
  const pad = (n: number) => String(n).padStart(2, "0");
  if (`${y}-${pad(m)}-${pad(d)}` < today) y += 1;
  const s = `${y}-${pad(m)}-${pad(d)}`;
  return new Date(s + "T00:00:00Z").toISOString().slice(0, 10) === s ? s : null;
}

const DATE =
  "(?:(오늘|내일|모레|글피)|(?:(다음\\s*주|담주|이번\\s*주)\\s*)?([월화수목금토일])요일|(\\d{1,2})\\s*월\\s*(\\d{1,2})\\s*일|(?<!\\d)(\\d{1,2})\\/(\\d{1,2})(?![\\d/])|(?<![\\d월/])(\\d{1,2})\\s*일)";
const TIME =
  "(?:\\s*(오전|오후)?\\s*(\\d{1,2})(?::(\\d{2})(?!\\d)|시(?!간)(?:\\s*(?:(\\d{1,2})분|(반)))?)(?:\\s*[~–-]\\s*(\\d{1,2}):(\\d{2}))?)?";
const TAIL = "(\\s*(?:전까지|까지|마감))?";
const RE = new RegExp(DATE + TIME + TAIL, "g");

function scan(text: string, today: string): Found[] {
  const out: Found[] = [];
  for (const m of text.matchAll(RE)) {
    const [, rel, week, wd, mo, md, sm, sd, onlyDay, ampm, h, mm, mi, half, eh, em, tail] = m;
    let day: string | null = null;
    if (rel) day = shift(today, ["오늘", "내일", "모레", "글피"].indexOf(rel));
    else if (wd) {
      const want = WEEK.indexOf(wd);
      if (week) {
        const monday = shift(today, -((dow(today) + 6) % 7));
        day = shift(monday, (week.startsWith("이번") ? 0 : 7) + ((want + 6) % 7));
      } else day = shift(today, (want - dow(today) + 7) % 7);
    } else if (mo) day = monthDay(today, Number(mo), Number(md));
    else if (sm) day = monthDay(today, Number(sm), Number(sd));
    else if (onlyDay) {
      const n = Number(onlyDay);
      const [y, mon] = today.split("-").map(Number);
      day = n >= Number(today.slice(8))
        ? monthDay(today, mon, n)
        : monthDay(`${y + (mon === 12 ? 1 : 0)}-01-01`, (mon % 12) + 1, n);
    }
    if (!day) continue;
    let min: number | undefined;
    if (h !== undefined) {
      let hour = Number(h);
      const minute = Number(mm ?? mi ?? (half ? 30 : 0));
      if (ampm) {
        if (hour < 1 || hour > 12) continue;
        hour = (hour % 12) + (ampm === "오후" ? 12 : 0);
      } else if (mm === undefined && hour >= 1 && hour <= 7) hour += 12; // "2시 반"은 보통 오후
      if (hour > 23 || minute > 59) continue;
      min = hour * 60 + minute;
    }
    const deadline = Boolean(tail);
    // 시각도 마감 말도 없는 날짜("금요일 회의록", "3일 동안")는 제안하지 않는다.
    if (min === undefined && !deadline) continue;
    // 숫자만 쓴 날짜("3일", "1/5")는 시각이나 마감 말이 붙을 때만 날짜로 본다(위에서 걸러짐).
    const end = eh !== undefined && Number(eh) < 24 && Number(em) < 60 ? Number(eh) * 60 + Number(em) : undefined;
    out.push({ day, min, deadline, from: m.index!, to: m.index! + m[0].length, end });
  }
  return out;
}

/** "10분 뒤", "1시간 반 후"처럼 지금부터 얼마 뒤. 분으로, 하루 안의 것만. */
const LATER = /(?<![\d.]|시\s*)(?:(\d{1,2})\s*시간(?:\s*(?:(\d{1,2})\s*분|(반)))?|(\d{1,3})\s*분)\s*(?:뒤|후)(?:에|쯤|까지)?(?![가-힣])/g;
export function laters(text: string): number[] {
  return [...text.matchAll(LATER)]
    .map(([, h, m, half, only]) => (only ? Number(only) : Number(h) * 60 + (half ? 30 : Number(m ?? 0))))
    .filter((n) => n > 0 && n <= 24 * 60);
}

/** 글에 든 날짜 표현. 시험과 다른 모듈이 쓰는 모양. */
export function whens(text: string, today: string): When[] {
  return scan(text, today).map(({ day, min, deadline }) => (min === undefined ? { day, deadline } : { day, min, deadline }));
}

/** 목록을 체크리스트로 바꾼 글. 바꿀 만한 목록이 없으면 null. */
export function toChecklist(md: string): string | null {
  if (md.includes("```") || /^\s*[-*+]\s+\[[ xX]\]/m.test(md)) return null;
  const lines = md.split("\n");
  const bullet = /^(\s*)(?:[-*+]|\d+[.)])\s+(.+)$/;
  if (lines.filter((l) => bullet.test(l)).length >= 2)
    return lines.map((l) => l.replace(bullet, (_, sp: string, t: string) => `${sp}* [ ] ${t}`)).join("\n");
  // 줄마다 짧은 할 일을 적은 메모. 첫 줄은 제목으로 둔다.
  const filled = lines.map((l, i) => [l.trim(), i] as const).filter(([t]) => t);
  const rest = filled.slice(1);
  const short = ([t]: readonly [string, number]) =>
    t.length <= 30 && !/^[#>|]/.test(t) && !/https?:\/\//.test(t) && !/[.!?。]$/.test(t);
  if (rest.length < 3 || !rest.every(short)) return null;
  const todo = new Set(rest.map(([, i]) => i));
  return lines.map((l, i) => (todo.has(i) ? `* [ ] ${l.trim()}` : l)).join("\n");
}

function dayLabel(day: string) {
  return `${Number(day.slice(5, 7))}/${Number(day.slice(8))}(${WEEK[dow(day)]})`;
}

/** 메모 하나에 띄울 제안(알림, 시간표, 체크리스트). 이미 물어본 것(asked)은 빼고, 최대 셋. */
export function nextActions(
  md: string,
  o: { today: string; now: Date; asked: string[]; open: [number, number] },
): Offer[] {
  // 종 메뉴의 "10분 뒤"와 같다: 적은 때부터 세고, 5분 먼저 알리지 않는다.
  const later = laters(md).sort((a, b) => a - b).find((n) => !o.asked.includes("later " + n));
  const text = md.replace(LATER, (s) => " ".repeat(s.length));
  const found = scan(text, o.today);
  // 날짜에 붙은 시각은 오늘 시각으로 다시 세지 않는다.
  let rest = text;
  for (const f of [...found].reverse()) rest = rest.slice(0, f.from) + " ".repeat(f.to - f.from) + rest.slice(f.to);
  const items: Found[] = [
    ...found,
    ...times(rest).map((min) => ({ day: o.today, min, deadline: false, from: 0, to: 0 })),
  ];
  const nowMin = o.now.getHours() * 60 + o.now.getMinutes();
  const local = (day: string, min: number) => {
    const d = new Date(day + "T00:00:00");
    d.setMinutes(min);
    return d;
  };
  const candidates = items
    .map((f) => {
      const alarmMin = f.min === undefined ? 9 * 60 : f.min - 5;
      const today = f.day === o.today && f.min !== undefined;
      return { f, at: local(f.day, alarmMin), alarmMin, key: today ? hh(f.min!) : `${f.day} ${hh(f.min ?? 540)}` };
    })
    .filter((c) => (c.f.day === o.today && c.f.min !== undefined ? c.f.min > nowMin + 5 : c.at > o.now))
    .filter((c) => !o.asked.includes(c.key))
    .sort((a, b) => a.at.getTime() - b.at.getTime());
  const out: Offer[] = [];
  const c = candidates[0];
  if (later !== undefined) {
    const at = new Date(o.now.getTime() + later * 60000);
    const label = (at.getDate() === o.now.getDate() ? "" : "내일 ") + hh(at.getHours() * 60 + at.getMinutes()) + " 알림";
    out.push({ kind: "alarm", key: "later " + later, at, label });
  } else if (c) {
    const todayLabel = c.f.day === o.today;
    out.push({ kind: "alarm", key: c.key, at: c.at, label: `${todayLabel ? "" : dayLabel(c.f.day) + " "}${hh(c.alarmMin)} 알림` });
    const start = c.f.min;
    const end = c.f.end !== undefined && start !== undefined && c.f.end > start ? c.f.end : start! + 60;
    // 시간표는 오늘과 내일, 금·토요일에는 월요일까지 쓸 수 있다.
    if (start !== undefined && !c.f.deadline && planDays(o.today).includes(c.f.day) && start >= o.open[0] * 60 && end <= o.open[1] * 60 && !o.asked.includes("slot " + c.key))
      out.push({
        kind: "slot",
        key: "slot " + c.key,
        day: c.f.day,
        start: hh(start),
        end: hh(end),
        label: `${todayLabel ? "" : dayLabel(c.f.day).replace(/\(.\)/, "") + " "}시간표 ${hh(start)}–${hh(end)}`,
      });
  }
  const list = toChecklist(md);
  if (list && !o.asked.includes("list")) out.push({ kind: "list", key: "list", label: "체크리스트로", md: list });
  return out;
}
