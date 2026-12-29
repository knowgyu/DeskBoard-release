/** An undo entry. Running it reverts the change and may return the entry that redoes it. */
export type Step = () => Promise<Step | void>;

/** 다시 해도 될 수 없는 단계가 던진다. 기록에서 빼서 그 앞의 일을 막지 않는다. */
export class Stale extends Error {
  toString() {
    return this.message;
  }
}

/** A change that can go back and forth: undo returns redo, redo returns undo. */
export function reversible(
  apply: () => Promise<unknown>,
  revert: () => Promise<unknown>,
): Step {
  const undo: Step = async () => {
    await revert();
    return redo;
  };
  const redo: Step = async () => {
    await apply();
    return undo;
  };
  return undo;
}

export type History = ReturnType<typeof createHistory>;
/** 되돌리기 기록. 새 일을 하면 다시 하기는 잊는다. */
export function createHistory() {
  let done: Step[] = [];
  let undone: Step[] = [];
  let turn = 0;
  /** 새 일을 한 횟수. */
  let news = 0;
  const push = (step: Step) => {
    turn++;
    news++;
    undone = [];
    done.push(step);
  };
  return {
    push,
    /** 기록에 무슨 일이든 있을 때마다 바뀐다. 이어지는 동작을 한 단계로 묶을 때 그 사이 다른 일이 없었는지 본다. */
    turn: () => turn,
    /** 이미 한 일을 적는다. apply는 다시 할 때, revert는 되돌릴 때 돈다. */
    record: (apply: () => Promise<unknown>, revert: () => Promise<unknown>) => push(reversible(apply, revert)),
    /** 실패하면 그 단계를 남겨 두고 이유를 던진다. Stale이면 빼고 던진다: 다음에 누르면 그 앞의 일을 되돌린다. */
    async undo() {
      const step = done.pop();
      if (!step) return;
      turn++;
      const was = news;
      try {
        const back = await step();
        // 되돌리는 사이 새 일을 했으면 다시 하기는 잊는다.
        if (back && news === was) undone.push(back);
      } catch (e) {
        if (!(e instanceof Stale)) done.push(step);
        throw e;
      }
    },
    async redo() {
      const step = undone.pop();
      if (!step) return;
      turn++;
      try {
        const back = await step();
        if (back) done.push(back);
      } catch (e) {
        if (!(e instanceof Stale)) undone.push(step);
        throw e;
      }
    },
    forget() {
      turn++;
      news++;
      done = [];
      undone = [];
    },
  };
}
