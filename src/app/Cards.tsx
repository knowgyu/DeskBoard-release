import { memo, useMemo, useRef } from "react";
import type { Mode } from "../board/align";
import type { Layout, Memo } from "../model";
import { Card } from "../memo/Card";

/** 카드가 부르는 일. 어느 메모인지 id로 받는다. */
export type CardActions = {
  bring: (id: string) => void;
  arrange: (mode: Mode) => void;
  blocked: () => void;
  patch: (id: string, c: Partial<Layout>) => void;
  back: (id: string) => void;
  remove: (id: string) => void;
  edit: (id: string) => void;
  changed: (m: Memo) => void;
  checked: (id: string, block: string) => void;
  group: () => void;
  leave: (id: string) => void;
  split: (id: string) => void;
};
type Look = {
  m: Memo;
  past?: string;
  selected: boolean;
  raised: boolean;
  selectionCount: number;
  start?: number;
  joins: boolean;
  leaves: boolean;
  splits: boolean;
};

/** 판을 옮기거나 다른 메모를 끄는 동안 바뀌지 않은 카드는 다시 그리지 않는다. 그래서 값만 받고 함수는 받지 않는다. */
const One = memo(function One({ m, joins, leaves, splits, act, ...look }: Look & { act: CardActions }) {
  const { id } = m;
  return (
    <Card
      m={m}
      {...look}
      bring={() => act.bring(id)}
      arrange={act.arrange}
      blocked={act.blocked}
      patch={(c) => act.patch(id, c)}
      back={() => act.back(id)}
      remove={() => act.remove(id)}
      edit={() => act.edit(id)}
      changed={act.changed}
      checked={(block) => act.checked(id, block)}
      join={joins ? act.group : undefined}
      leave={leaves ? () => act.leave(id) : undefined}
      split={splits ? () => act.split(id) : undefined}
    />
  );
});

/** 보이는 메모들. 카드가 쥔 함수는 늘 같지만, 부르면 가장 새 상태의 일을 한다. */
export function Cards({ memos, look, actions }: { memos: Memo[]; look: (m: Memo) => Omit<Look, "m">; actions: CardActions }) {
  const live = useRef(actions);
  live.current = actions;
  const act = useMemo(
    () =>
      Object.fromEntries(
        Object.keys(actions).map((k) => [k, (...a: unknown[]) => (live.current[k as keyof CardActions] as (...a: unknown[]) => unknown)(...a)]),
      ) as CardActions,
    [],
  );
  return (
    <>
      {memos.map((m) => (
        <One key={m.id} m={m} act={act} {...look(m)} />
      ))}
    </>
  );
}
