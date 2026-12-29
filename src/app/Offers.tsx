import { useEffect, useState } from "react";
import { Bell, CalendarClock, ListChecks, X } from "lucide-react";
import type { Desk } from "../desk/desk";
import { CHANGED } from "../desk/rewrite";
import { addSlot, titleOf } from "../desk/slots";
import { convert } from "../memo/convert";
import { nextActions, toChecklist, type Offer } from "../memo/plan";
import type { Memo } from "../model";

const ICONS = { alarm: Bell, slot: CalendarClock, list: ListChecks };

/** FR-70: 글에 든 날짜·시각·목록으로 알림·시간표·체크리스트를 제안한다. 한 번 보인 제안은 다시 묻지 않는다. */
export function useOffers(desk: Desk) {
  const { prefs, latest, find, patch, say } = desk;
  const [offer, suggest] = useState<{ id: string; items: Offer[] }>();
  function propose(m: Memo) {
    const d = latest.current;
    if (!d || d.day !== d.today || prefs?.hints === false || m.editLock || m.kind !== "text") return;
    const items = nextActions(m.md, {
      today: d.today,
      now: new Date(),
      asked: m.asked ?? [],
      open: [prefs?.start ?? 7, prefs?.end ?? 19],
    }).filter((o) => o.kind !== "alarm" || !m.alarm || m.alarm.fired);
    if (!items.length) return;
    void patch([{ id: m.id, asked: [...(m.asked ?? []), ...items.map((o) => o.key)] }]);
    suggest({ id: m.id, items });
  }
  useEffect(() => {
    desk.written.current = propose;
  });
  async function take(o: Offer) {
    const m = offer && find(offer.id);
    if (!m) return;
    suggest((v) => v && { ...v, items: v.items.filter((x) => x !== o) });
    if (o.kind === "alarm") return patch([{ id: m.id, alarm: { at: o.at.toISOString(), fired: false } }]);
    if (o.kind === "slot") {
      await addSlot(o.day, { start: o.start, end: o.end, title: titleOf(m.md), memo: m.id });
      return say("시간표에 넣었어요");
    }
    // 제안한 뒤에 글을 더 썼을 수 있다. 그때의 글이 아니라 지금 글을 바꾼다(#27).
    const { blocks } = await convert();
    const now = desk.now(m.id);
    const md = now && toChecklist(now.md);
    if (!md) return say(CHANGED);
    await desk.rewrite(now, blocks(md), md).catch((e) => say(String(e)));
  }
  const memo = offer && desk.day?.memos.find((m) => m.id === offer.id);
  const shown = !!memo && !desk.past && !memo.editLock;
  return {
    // 다시 써서 목록이 아니게 된 글에는 체크리스트 제안을 보이지 않는다.
    items: shown ? offer.items.filter((o) => o.kind !== "list" || toChecklist(memo.md)) : [],
    take,
    close: () => suggest(undefined),
  };
}

export function Offers({ items, take, close }: ReturnType<typeof useOffers>) {
  if (!items.length) return null;
  return (
    <div className="offer ui-label">
      {items.map((o) => {
        const Icon = ICONS[o.kind];
        return (
          <button key={o.key} className="chip" onClick={() => void take(o)}>
            <Icon size={14} />
            {o.label}
          </button>
        );
      })}
      <button onClick={close}>
        <X />
      </button>
    </div>
  );
}
