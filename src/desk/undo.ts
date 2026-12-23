/** An undo entry. Running it reverts the change and may return the entry that redoes it. */
export type Step = () => Promise<Step | void>;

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
  const push = (step: Step) => {
    undone = [];
    done.push(step);
  };
  return {
    push,
    /** 이미 한 일을 적는다. apply는 다시 할 때, revert는 되돌릴 때 돈다. */
    record: (apply: () => Promise<unknown>, revert: () => Promise<unknown>) => push(reversible(apply, revert)),
    /** 실패하면 그 단계를 남겨 두고 이유를 던진다. */
    async undo() {
      const step = done.pop();
      if (!step) return;
      try {
        const back = await step();
        if (back) undone.push(back);
      } catch (e) {
        done.push(step);
        throw e;
      }
    },
    async redo() {
      const step = undone.pop();
      if (!step) return;
      try {
        const back = await step();
        if (back) done.push(back);
      } catch (e) {
        undone.push(step);
        throw e;
      }
    },
    forget() {
      done = [];
      undone = [];
    },
  };
}
