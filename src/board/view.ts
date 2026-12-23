/** 왼쪽 달력과 오른쪽 시간표 사이, 메모가 가려지지 않는 판의 빈 영역 (화면 좌표). */
export function free() {
  const top = (document.querySelector("header")?.getBoundingClientRect().bottom ?? 48) + 24;
  const a = document.querySelector(".archive")?.getBoundingClientRect();
  const s = document.querySelector(".schedule")?.getBoundingClientRect();
  const left = (a && a.width ? a.right : 0) + 24;
  const right = (s && s.width ? s.left : innerWidth) - 24;
  const bottom = innerHeight - 96;
  return { left, top, right: Math.max(left + 200, right), bottom: Math.max(top + 200, bottom) };
}
/** 메모 하나를 빈 영역 가운데에 놓는 보기 (배율 1). */
export function centered(m: { x: number; y: number; w: number; h: number | null }) {
  const f = free();
  return {
    zoom: 1,
    x: (f.left + f.right) / 2 - m.x - m.w / 2,
    y: (f.top + f.bottom) / 2 - m.y - (m.h ?? 172) / 2,
  };
}
/** 홈: 오늘 메모가 모두 빈 영역에 들어오게 (배율은 최대 100%). */
export function fit(memos: { x: number; y: number; w: number; h: number | null; torn: unknown }[]) {
  const f = free();
  const ms = memos.filter((m) => !m.torn);
  if (!ms.length) return { x: f.left, y: f.top, zoom: 1 };
  const x0 = Math.min(...ms.map((m) => m.x)),
    y0 = Math.min(...ms.map((m) => m.y)),
    x1 = Math.max(...ms.map((m) => m.x + m.w)),
    y1 = Math.max(...ms.map((m) => m.y + (m.h ?? 172)));
  const zoom = Math.max(
    0.25,
    Math.min(1, (f.right - f.left) / (x1 - x0), (f.bottom - f.top) / (y1 - y0)),
  );
  return {
    zoom,
    x: f.left + (f.right - f.left - (x1 - x0) * zoom) / 2 - x0 * zoom,
    y: f.top - y0 * zoom + Math.max(0, (f.bottom - f.top - (y1 - y0) * zoom) / 2),
  };
}
