import { describe, expect, it } from "vitest";
import { alarmText, dayName, dayText, inText, planDays } from "./dates";

describe("날짜 말투", () => {
  it("가까운 날은 부르는 말, 먼 날은 날짜", () => {
    const t = "2026-12-22";
    expect(dayName(t, t)).toBe("오늘");
    expect(dayName("2026-12-21", t)).toBe("어제 · 월요일");
    expect(dayName("2026-12-16", t)).toBe("수요일");
    expect(dayName("2026-12-15", t)).toBe("12월 15일 화요일");
    expect(dayName("2025-12-31", "2026-01-01")).toBe("어제 · 수요일");
    expect(dayName("2025-12-22", t)).toBe("2025년 12월 22일 월요일");
    expect(dayText(t)).toBe("12월 22일 화요일");
  });
  it("금·토요일에는 월요일 일정도", () => {
    expect(planDays("2026-12-24")).toEqual(["2026-12-24", "2026-12-25"]);
    expect(planDays("2026-12-25")).toEqual(["2026-12-25", "2026-12-26", "2026-12-28"]);
    expect(planDays("2026-12-26")).toEqual(["2026-12-26", "2026-12-27", "2026-12-28"]);
    expect(planDays("2026-12-27")).toEqual(["2026-12-27", "2026-12-28"]);
  });
  it("다른 날 알림은 날을 붙인다", () => {
    const now = new Date("2026-12-22T18:00:00");
    const t = (s: string) => alarmText(new Date(s), now);
    expect(t("2026-12-22T19:30:00")).toBe("19:30");
    expect(t("2026-12-23T00:10:00")).toBe("내일 00:10");
    expect(t("2026-12-25T09:00:00")).toBe("금 09:00");
    expect(t("2026-12-21T09:00:00")).toBe("어제 09:00");
    expect(t("2027-01-05T09:00:00")).toBe("1/5 09:00");
  });
  it("남은 시간", () => {
    expect(inText(0)).toBe("0분 뒤");
    expect(inText(28)).toBe("28분 뒤");
    expect(inText(60)).toBe("1시간 뒤");
    expect(inText(125)).toBe("2시간 5분 뒤");
  });
});
