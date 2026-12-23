import { api } from "../ipc";
import { convert } from "../memo/convert";
import type { Block } from "../model";
import type { Desk } from "./desk";
import type { Memos } from "./memos";
import { addSlot, nextFree, removeSlot } from "./slots";

/** 아침 확인 띠에서 하는 일(FR-71·72). */
export function todoActions(desk: Desk, memos: Memos) {
  const { find, history, prefs, say } = desk;
  /** 오래 남은 할 일 아래에 빈 하위 할 일 둘을 넣고 그 메모를 편집한다. */
  async function split(memo: string, block: string) {
    const m = find(memo);
    if (!m || m.editLock) return false;
    const blank = () => ({ id: crypto.randomUUID(), type: "checkListItem", props: { checked: false }, content: [], children: [] });
    let found = false;
    const walk = (bs: Block[]): Block[] =>
      bs.map((b) => {
        const children = walk(b.children ?? []);
        if (b.id !== block) return { ...b, children };
        found = true;
        return { ...b, children: [...children, blank(), blank()] };
      });
    const blocks = walk(m.blocks ?? []);
    if (!found) return false;
    await desk.rewrite(m, blocks, (await convert()).markdown(blocks));
    desk.focus(memo);
    desk.edit({ id: memo, start: performance.now() });
    return true;
  }
  /** 시간표의 다음 빈 한 시간에 넣는다. */
  async function schedule(memo: string, text: string) {
    const { day, when, start, end } = await nextFree(desk.latest.current!.today, [prefs?.start ?? 7, prefs?.end ?? 19]);
    const slot = { start, end, title: text.length > 40 ? text.slice(0, 40) + "…" : text, memo };
    const id = await addSlot(day, slot);
    history.record(() => addSlot(day, { ...slot, id }), () => removeSlot(day, id));
    say(`${when} ${start} 시간표에 넣었어요`);
  }
  /** 지난주 돌아보기를 화면 가운데 새 메모로 남긴다. */
  async function week(md: string) {
    const m = await api.create(desk.point(innerWidth / 2 - 160 * desk.z, innerHeight / 2 - 120 * desk.z), "text", md);
    desk.add(m);
    history.record(() => memos.revive([m.id]), () => memos.gone([m.id]));
    requestAnimationFrame(() => desk.focus(m.id));
    say("지난주 돌아보기를 메모로 남겼어요");
  }
  return { split, schedule, week };
}
