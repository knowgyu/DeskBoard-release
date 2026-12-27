import type { Day } from "../model";

type View = Day["view"];
type Spot = { day: string; view: View };
export const sameView = (a: View, b: View) => a.x === b.x && a.y === b.y && a.zoom === b.zoom;

/** 판을 보던 자리를 저장한다. 화면은 바로 움직이고, 저장은 손을 멈춘 뒤 마지막 자리만 한 번 한다(#16). */
export function createViews(send: (day: string, view: View) => Promise<unknown>, ms = 250) {
  let saved: Spot | undefined;
  let want: Spot | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let tail: Promise<unknown> = Promise.resolve();
  let turn = 0;
  const is = (s: Spot | undefined, day: string, view: View) => !!s && s.day === day && sameView(s.view, view);
  /** 기다리는 것을 지금 보내고, 보낸 것이 끝날 때까지 기다린다. 실패해도 던지지 않고 안내로 알린다. */
  function flush() {
    clearTimeout(timer);
    const w = want;
    want = undefined;
    if (w) {
      saved = w;
      tail = Promise.all([tail, send(w.day, w.view)]).catch((e) => {
        if (saved === w) saved = undefined;
        void Promise.reject(e);
      });
    }
    return tail;
  }
  return {
    flush,
    /** 화면이 움직인 횟수. 판을 불러오는 사이 움직였는지 본다. */
    turn: () => turn,
    /** 디스크에서 읽은 자리. */
    seen: (day: string, view: View) => void (want || (saved = { day, view })),
    /** day: 움직인 날. 저장하기 전에 날이 넘어가도 그날 판에 남는다. */
    put(day: string, view: View) {
      turn++;
      if (want && want.day !== day) void flush();
      clearTimeout(timer);
      want = is(saved, day, view) ? undefined : { day, view };
      if (want) timer = setTimeout(flush, ms);
    },
  };
}
