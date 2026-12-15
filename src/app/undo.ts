import type { MutableRefObject } from "react";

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

/** An undo stack whose push (a new change) forgets what could be redone. */
export function undoStack(redo: MutableRefObject<Step[]>): Step[] {
  const stack: Step[] = [];
  stack.push = (...steps: Step[]) => {
    redo.current = [];
    return Array.prototype.push.apply(stack, steps);
  };
  return stack;
}
