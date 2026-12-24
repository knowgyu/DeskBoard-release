// 움직임. 길이와 모양은 tokens.css에서 읽는다. 동작 줄이기에서는 길이가 0ms라 바로 바뀐다(#12).
const token = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
/** CSS 시간 값을 ms로. 빌드한 CSS는 200ms를 .2s로 줄여 쓰므로 단위를 본다. */
export function ms(v: string) {
  const t = v.trim();
  const n = parseFloat(t) || 0;
  return t.endsWith("ms") ? n : n * 1000;
}
export function duration(name: "--dur-fast" | "--dur-base" | "--dur-rollover" = "--dur-base") {
  return ms(token(name));
}
/** 자석에 막 붙은 메모가 살짝 넘쳤다 제자리로 온다. by는 붙기 직전 자리까지의 거리.
 *  끄는 자리(transform)와 다른 속성(translate)이라, 붙는 도중에 더 끌어도 손을 바로 따라간다. */
export function settleIn(nodes: Iterable<Element | null | undefined>, by: { x: number; y: number }) {
  const length = duration();
  if (!length || (!by.x && !by.y)) return;
  const from = { translate: `${by.x}px ${by.y}px` };
  for (const n of nodes) n?.animate([from, { translate: "0px 0px" }], { duration: length, easing: token("--ease-snap") });
}
/** 하루 넘기기: 보관되는 메모가 달력 쪽으로 작아지며 사라진다. 남는 메모는 그대로 있다.
 *  보낼 메모가 있을 때만 begin을 부르고 움직인다. */
export async function sweep(stay: Set<string>, begin: () => void) {
  const whole = duration("--dur-rollover");
  if (!whole || document.hidden) return;
  const seen = [...document.querySelectorAll<HTMLElement>("main article[data-id]")]
    .filter((n) => !stay.has(n.dataset.id!))
    .map((n) => ({ n, r: n.getBoundingClientRect() }))
    .filter(({ r }) => r.right > 0 && r.bottom > 0 && r.left < innerWidth && r.top < innerHeight);
  const to = (document.querySelector('.month button[data-today="true"]') ?? document.querySelector(".archive"))?.getBoundingClientRect();
  if (!seen.length || !to) return;
  begin();
  await Promise.all(
    seen.map(({ n, r }) => {
      // 판의 확대 배율을 뺀 거리.
      const k = r.width / n.offsetWidth || 1;
      const x = (to.x + to.width / 2 - r.x - r.width / 2) / k;
      const y = (to.y + to.height / 2 - r.y - r.height / 2) / k;
      const move = n.animate([{}, { opacity: 0, translate: `${x}px ${y}px`, scale: 0.6 }], {
        delay: whole / 3, duration: (whole * 4) / 9, easing: token("--ease-out"), fill: "forwards",
      });
      return move.finished.catch(() => {});
    }),
  );
}
