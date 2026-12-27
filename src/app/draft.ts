import { useRef, useState } from "react";

/** 저장한 값을 받아들이되, 저장하는 사이 사용자가 더 고친 칸(sent와 달라진 칸)은 그대로 둔다. */
export function rebase<T extends object>(draft: T, sent: T, saved: T): T {
  const next = { ...saved };
  for (const k of Object.keys({ ...sent, ...draft }) as (keyof T)[]) if (draft[k] !== sent[k]) next[k] = draft[k];
  return next;
}
/** 한 번에 하나씩, 부른 차례대로. 앞의 저장이 늦어도 뒤의 저장을 앞지르거나 덮지 않는다. */
export function createLine() {
  let tail: Promise<unknown> = Promise.resolve();
  return {
    run<T>(job: () => Promise<T>): Promise<T> {
      const done = tail.then(job);
      tail = done.catch(() => {});
      return done;
    },
    /** 지금까지 부른 저장이 모두 끝날 때까지. */
    idle: () => tail,
  };
}
/** 기다렸다 이어지는 저장이 그릴 때의 값이 아니라 지금 값을 보게 한다. */
export function useLive<T extends object>(first: T) {
  const [state, draw] = useState(first);
  const live = useRef(first);
  const line = useRef(createLine()).current;
  const put = (next: Partial<T>) => draw((live.current = { ...live.current, ...next }));
  return { state, live, put, line };
}
