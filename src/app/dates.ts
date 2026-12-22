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
/** "28분 뒤", "1시간 5분 뒤". */
export function inText(min: number) {
  const h = Math.floor(min / 60),
    m = min % 60;
  return [h && h + "시간", (m || !h) && m + "분"].filter(Boolean).join(" ") + " 뒤";
}
