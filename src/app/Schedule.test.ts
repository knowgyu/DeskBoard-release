import { describe, expect, it } from "vitest";
import { titleOf } from "../desk/slots";
import { lanes } from "./Schedule";
import { bytes, since } from "../memo/Card";

describe("시간표", () => {
  it("메모 첫 줄에서 Markdown 기호를 뺀 제목 (#14)", () => {
    expect(titleOf("- [ ] 보고서 보내기\n- [ ] 회의")).toBe("보고서 보내기");
    expect(titleOf("\n## **주간** 회의")).toBe("주간 회의");
    expect(titleOf("1. 첫째")).toBe("첫째");
    expect(titleOf("* [x] 끝")).toBe("끝");
    expect(titleOf("|  |  |\n| --- | --- |\n| 품목 | 수량 |")).toBe("품목 · 수량");
  });
  it("겹치는 일정은 나란히, 안 겹치면 한 줄 (#12)", () => {
    const r = lanes([
      { id: "a", start: "09:00", end: "10:00" },
      { id: "b", start: "09:30", end: "10:30" },
      { id: "c", start: "10:30", end: "11:00" },
      { id: "d", start: "09:00", end: "09:30" },
    ]);
    expect(r.get("a")).toEqual([0, 2]);
    expect(r.get("d")).toEqual([1, 2]);
    expect(r.get("b")).toEqual([1, 2]);
    expect(r.get("c")).toEqual([0, 1]);
  });
});
describe("메모 표시", () => {
  it("파일 크기는 KB·MB로 (#13)", () => {
    expect(bytes(512)).toBe("512 B");
    expect(bytes(1536)).toBe("1.5 KB");
    expect(bytes(1234567)).toBe("1.2 MB");
    expect(bytes(50 * 1024 * 1024)).toBe("50 MB");
  });
  it("이월 메모는 처음 쓴 날을 보인다 (#15)", () => {
    expect(since("2026-12-11")).toBe("12/11부터");
  });
});
