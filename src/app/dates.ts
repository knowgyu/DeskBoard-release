// 화면에 보이는 날짜 말투. 저장 형식(YYYY-MM-DD)은 그대로 두고 보일 때만 바꾼다.
const week = "일월화수목금토";
const at = (day: string) => new Date(day + "T12:00Z");
/** "12월 22일 화요일". 올해가 아니면 연도를 붙인다. */
export function dayText(day: string, today = day) {
  const d = at(day);
  return (
    (day.slice(0, 4) === today.slice(0, 4) ? "" : d.getUTCFullYear() + "년 ") +
    `${d.getUTCMonth() + 1}월 ${d.getUTCDate()}일 ${week[d.getUTCDay()]}요일`
  );
}
/** 오늘·어제와 최근 6일은 부르는 말로, 그보다 멀면 날짜로. */
export function dayName(day: string, today: string) {
  const ago = Math.round((+at(today) - +at(day)) / 86400000);
  const w = week[at(day).getUTCDay()] + "요일";
  if (ago === 0) return "오늘";
  if (ago === 1) return "어제 · " + w;
  if (ago > 1 && ago < 7) return w;
  return dayText(day, today);
}
const add = (day: string, n: number) => {
  const d = at(day);
  d.setUTCDate(d.getUTCDate() + n);
  return d.toISOString().slice(0, 10);
};
/** 시간표에 쓸 수 있는 날: 오늘과 내일, 금·토요일에는 월요일도. Rust의 `plan_until`과 같다. */
export function planDays(today: string) {
  const w = at(today).getUTCDay();
  return [today, add(today, 1), ...(w === 5 ? [add(today, 3)] : w === 6 ? [add(today, 2)] : [])];
}
/** 알림 시각: 오늘이면 "09:00", 다른 날이면 "내일 09:00", "금 09:00", "1/5 09:00". */
export function alarmText(when: Date, now = new Date()) {
  const local = (d: Date) => new Date(+d - d.getTimezoneOffset() * 60000).toISOString().slice(0, 10);
  const time = when.toTimeString().slice(0, 5);
  const days = Math.round((+at(local(when)) - +at(local(now))) / 86400000);
  if (!days) return time;
  if (days === 1) return "내일 " + time;
  if (days === -1) return "어제 " + time;
  if (Math.abs(days) < 7) return week[when.getDay()] + " " + time;
  return `${when.getMonth() + 1}/${when.getDate()} ${time}`;
}
/** "28분 뒤", "1시간 5분 뒤". */
export function inText(min: number) {
  const h = Math.floor(min / 60),
    m = min % 60;
  return [h && h + "시간", (m || !h) && m + "분"].filter(Boolean).join(" ") + " 뒤";
}
