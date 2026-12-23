import { test, expect } from "vitest";
import { nextActions, toChecklist, whens } from "./plan";

// 2026-12-17 is a Thursday.
const today = "2026-12-17";
const at = (s: string) => new Date(s);

test("FR70_relative_days_and_times", () => {
  expect(whens("내일 오전 10시 회의", today)).toEqual([{ day: "2026-12-18", min: 600, deadline: false }]);
  expect(whens("모레 15:30", today)).toEqual([{ day: "2026-12-19", min: 930, deadline: false }]);
  expect(whens("금요일까지 견적 회신", today)).toEqual([{ day: "2026-12-18", deadline: true }]);
  expect(whens("목요일 마감", today)).toEqual([{ day: "2026-12-17", deadline: true }]);
  expect(whens("다음 주 화요일 2시 반", today)).toEqual([{ day: "2026-12-22", min: 870, deadline: false }]);
  expect(whens("이번 주 토요일 오후 1시", today)).toEqual([{ day: "2026-12-19", min: 780, deadline: false }]);
  expect(whens("12월 24일까지", today)).toEqual([{ day: "2026-12-24", deadline: true }]);
  expect(whens("1/5 14:00 킥오프", today)).toEqual([{ day: "2027-01-05", min: 840, deadline: false }]);
  expect(whens("20일 마감", today)).toEqual([{ day: "2026-12-20", deadline: true }]);
  expect(whens("3일 마감", today)).toEqual([{ day: "2027-01-03", deadline: true }]);
});

test("FR70_ignores_plain_dates_and_numbers", () => {
  // 시각도 마감 말도 없으면 제안하지 않는다.
  expect(whens("금요일 회의록", today)).toEqual([]);
  expect(whens("3일 동안 출장", today)).toEqual([]);
  expect(whens("12월 24일 회의", today)).toEqual([]);
  expect(whens("2026-12-17 보고서", today)).toEqual([]);
  expect(whens("1/2 정도 남음", today)).toEqual([]);
});

test("FR70_offers_alarm_and_slot_for_today_time", () => {
  const o = nextActions("오후 3시 회의", { today, now: at("2026-12-17T10:00:00"), asked: [], open: [7, 19] });
  expect(o.map((x) => x.kind)).toEqual(["alarm", "slot"]);
  expect(o[0]).toMatchObject({ key: "15:00", label: "14:55 알림" });
  expect(o[1]).toMatchObject({ day: today, start: "15:00", end: "16:00", label: "시간표 15:00–16:00" });
});

test("FR70_future_deadline_and_range", () => {
  const o = nextActions("금요일까지 회신", { today, now: at("2026-12-17T10:00:00"), asked: [], open: [7, 19] });
  expect(o).toHaveLength(1);
  expect(o[0]).toMatchObject({ kind: "alarm", label: "12/18(금) 09:00 알림" });
  expect((o[0] as { at: Date }).at.getHours()).toBe(9);
  const r = nextActions("내일 14:00~15:30 리뷰", { today, now: at("2026-12-17T10:00:00"), asked: [], open: [7, 19] });
  expect(r[1]).toMatchObject({ kind: "slot", day: "2026-12-18", start: "14:00", end: "15:30" });
});

test("FR70_respects_asked_past_and_hours", () => {
  const opts = { today, now: at("2026-12-17T16:00:00"), asked: [] as string[], open: [7, 19] as [number, number] };
  expect(nextActions("오후 3시 회의", opts)).toEqual([]);
  expect(nextActions("오후 9시 통화", opts).map((x) => x.kind)).toEqual(["alarm"]);
  // 시간표는 오늘·내일만: 다음 주 일정은 알림만.
  expect(nextActions("다음 주 화요일 10시 회의", opts).map((x) => x.kind)).toEqual(["alarm"]);
  const first = nextActions("내일 10시 회의", opts);
  expect(nextActions("내일 10시 회의", { ...opts, asked: first.map((x) => x.key) })).toEqual([]);
});

test("FR70_friday_offers_monday_slot", () => {
  const o = nextActions("월요일 10시 회의", { today: "2026-12-18", now: at("2026-12-18T16:00:00"), asked: [], open: [7, 19] });
  expect(o[1]).toMatchObject({ kind: "slot", day: "2026-12-21", start: "10:00" });
});

test("FR70_checklist_from_bullets_and_lines", () => {
  expect(toChecklist("할 일\n- 견적서\n- 단가표")).toBe("할 일\n* [ ] 견적서\n* [ ] 단가표");
  expect(toChecklist("1. 하나\n2. 둘")).toBe("* [ ] 하나\n* [ ] 둘");
  expect(toChecklist("오늘 할 일:\n견적서 보내기\n단가표 확인\n회의록 정리")).toBe(
    "오늘 할 일:\n* [ ] 견적서 보내기\n* [ ] 단가표 확인\n* [ ] 회의록 정리",
  );
  expect(toChecklist("견적서 보내기\n단가표 확인")).toBeNull();
  expect(toChecklist("* [ ] 이미 있음\n- 하나\n- 둘")).toBeNull();
  expect(toChecklist("회의 메모\n오늘은 결론이 났다.\n일정은 다음 주다.\n담당은 미정이다.")).toBeNull();
  expect(toChecklist("```\na\nb\nc\n```")).toBeNull();
  const o = nextActions("- 하나\n- 둘", { today, now: at("2026-12-17T10:00:00"), asked: [], open: [7, 19] });
  expect(o).toEqual([{ kind: "list", key: "list", label: "체크리스트로", md: "* [ ] 하나\n* [ ] 둘" }]);
  expect(nextActions("- 하나\n- 둘", { today, now: at("2026-12-17T10:00:00"), asked: ["list"], open: [7, 19] })).toEqual([]);
});

test("FR70_offers_an_alarm_some_minutes_later", () => {
  const opts = { today, now: at("2026-12-17T21:15:00"), asked: [] as string[], open: [7, 19] as [number, number] };
  const one = (s: string) => nextActions(s, opts)[0] as { kind: string; label: string; at: Date } | undefined;
  expect(nextActions("10분 뒤에 전화하기", opts)).toEqual([{ kind: "alarm", key: "later 10", label: "21:25 알림", at: at("2026-12-17T21:25:00") }]);
  expect(one("1시간 반 후 출발")?.label).toBe("22:45 알림");
  expect(one("2시간 30분 뒤 확인")?.label).toBe("23:45 알림");
  expect(one("3시간 뒤 확인")?.label).toBe("내일 00:15 알림");
  expect(nextActions("10분 뒤에 전화하기", { ...opts, asked: ["later 10"] })).toEqual([]);
  // 걸리는 시간이나 다른 뜻은 시각이 아니다.
  for (const s of ["10분 동안 쉬기", "30분 뒤로 미룸", "5시간 후기 쓰기", "0분 뒤", "3시 30분 뒤풀이", "23시간 걸림", "내일 3시간 교육"]) expect(nextActions(s, opts)).toEqual([]);
});
