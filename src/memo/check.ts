import type { Memo } from "../model";
import { keeper, RETRYING } from "./keep";
import { markdown, toggle } from "./render";

/** 체크를 화면에 먼저 보이고 저장한다. 저장을 기다렸다 그리면, 그 사이 누른 다음 체크가 앞의 것을 덮는다.
 *  done: 체크가 남게 되었을 때(잠깐 막혀 다시 하는 중이어도). 되돌리기에 적는다. */
export async function check(
  m: Memo,
  block: string,
  show: (m: Memo) => void,
  done = () => {},
  keep: Pick<typeof keeper, "save" | "unsaved"> = keeper,
) {
  const blocks = toggle(m.blocks, block);
  const md = markdown(blocks, m.md);
  show({ ...m, blocks, md });
  try {
    const saved = await keep.save(m, blocks, md);
    // 그 사이 또 눌렀으면 화면이 더 새 것이다.
    if (!keep.unsaved(m.id)) show(saved);
    done();
  } catch (e) {
    if (e === RETRYING) done();
    else if (!keep.unsaved(m.id)) show(m);
    throw e;
  }
}
