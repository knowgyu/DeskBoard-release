import { describe as group, expect, it } from "vitest";
import { describe, josa } from "./Assist";
group("FR53 suggestion wording", () => {
  it("picks the particle from the last syllable", () => {
    expect(josa("번호", "을를")).toBe("를");
    expect(josa("회의실", "을를")).toBe("을");
    expect(josa("회의", "으로")).toBe("로");
    expect(josa("파일", "으로")).toBe("로");
    expect(josa("수첩", "으로")).toBe("으로");
    expect(josa("ABC", "을를")).toBe("을(를)");
  });
  it("describes each action", () => {
    const base = { reason: "", status: "open" as const };
    expect(
      describe({
        ...base,
        action: "pin",
        ids: ["a"],
        names: ["자주 거는 번호"],
      }),
    ).toBe("“자주 거는 번호”를 고정 메모로 옮겨요");
    expect(
      describe({
        ...base,
        action: "merge",
        ids: ["a", "b"],
        names: ["x"],
        title: "주간 회의",
      }),
    ).toBe("메모 2개를 “주간 회의”로 합쳐요");
    expect(
      describe({
        ...base,
        action: "to_timetable",
        ids: ["a"],
        title: "주간 회의",
        start: "15:00",
        end: "16:00",
      }),
    ).toBe("오늘 15:00~16:00 “주간 회의”를 시간표에 넣어요");
  });
});
