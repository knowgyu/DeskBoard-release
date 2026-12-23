import { describe, expect, it } from "vitest";
import { freeSlot } from "../desk/slots";
import { dayLabel, weekNote } from "./Morning";

describe("FR-71·72 아침 확인", () => {
  it("FR71_free_slot_skips_busy_and_rounds_to_half_hour", () => {
    const rows = [
      { start: "09:00", end: "10:00" },
      { start: "10:30", end: "11:00" },
    ];
    expect(freeSlot(rows, 9 * 60, 19 * 60)).toEqual({ start: "11:00", end: "12:00" });
    expect(freeSlot([], 13 * 60 + 5, 19 * 60)).toEqual({ start: "13:30", end: "14:30" });
    expect(freeSlot([], 18 * 60 + 10, 19 * 60)).toBeUndefined();
    expect(freeSlot([{ start: "07:00", end: "19:00" }], 7 * 60, 19 * 60)).toBeUndefined();
  });
  it("FR72_week_note_is_plain_list_not_checklist", () => {
    const md = weekNote(
      {
        from: "2026-12-07",
        to: "2026-12-13",
        done: [{ id: "a", memo: "m", text: "단가표 확인" }],
        left: [{ id: "b", memo: "m", text: "견적서 보내기" }],
        slots: [{ day: "2026-12-08", start: "10:00", end: "11:00", title: "주간 회의" }],
      },
      "견적 일을 이어 갔어요.",
    );
    expect(md).toBe(
      "### 지난주 돌아보기 (12/7–12/13)\n\n견적 일을 이어 갔어요.\n\n**끝낸 일**\n- 단가표 확인\n\n**일정**\n- 12/8(화) 10:00 주간 회의\n\n**남은 일**\n- 견적서 보내기\n",
    );
    expect(md).not.toContain("[ ]");
    expect(dayLabel("2026-12-14")).toBe("12/14(월)");
  });
});
