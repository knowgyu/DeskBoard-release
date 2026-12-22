import { describe, expect, it } from "vitest";
import { dayName, dayText, inText } from "./dates";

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
  it("남은 시간", () => {
    expect(inText(0)).toBe("0분 뒤");
    expect(inText(28)).toBe("28분 뒤");
    expect(inText(60)).toBe("1시간 뒤");
    expect(inText(125)).toBe("2시간 5분 뒤");
  });
});
