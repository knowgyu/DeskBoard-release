import { expect, test } from "vitest";
import { lines, linesMd } from "./Entry";
test("빠른_입력칸의_여러_줄은_줄마다_블록", () => {
  expect(lines("첫 줄\n\n[] 할 일").map((b) => b.type)).toEqual(["paragraph", "paragraph", "checkListItem"]);
  expect(linesMd("첫 줄\n[] 할 일")).toBe("첫 줄\n\n- [ ] 할 일");
});
