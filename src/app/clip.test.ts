import { expect, test } from "vitest";
import { imageOf, textOfMemos } from "./clip";
import type { Memo } from "../model";
test("글_메모_안의_이미지도_이미지로_복사", () => {
  const m = {
    kind: "text",
    blocks: [
      { type: "paragraph", content: "캡처" },
      { type: "image", props: { url: "../images/m_1-1.png" } },
    ],
  } as unknown as Memo;
  expect(imageOf(m)).toBe("../images/m_1-1.png");
  expect(imageOf({ ...m, blocks: [{ type: "paragraph", content: "글" }] } as unknown as Memo)).toBeUndefined();
});
test("FR73_슬라이드_메모는_미리보기를_이미지로_복사", () => {
  const m = {
    kind: "image",
    slide: "sha256:00",
    slides: 1,
    blocks: [{ type: "image", props: { url: "../images/m_2-1.png" } }],
    md: "![이미지](../images/m_2-1.png)",
  } as unknown as Memo;
  expect(imageOf(m)).toBe("../images/m_2-1.png");
});
test("표_메모는_엑셀에_칸으로_붙게_복사", () => {
  const table = { type: "table", content: { rows: [{ cells: ["품목", "수량"] }, { cells: ["볼펜", { content: [{ type: "text", text: "10" }] }] }] } };
  const m = { kind: "text", md: "| 품목 | 수량 |", blocks: [table, { type: "paragraph", content: [] }] } as unknown as Memo;
  expect(textOfMemos([m])).toBe("품목\t수량\n볼펜\t10");
  expect(textOfMemos([{ ...m, blocks: [...m.blocks, { type: "paragraph", content: "메모" }] }])).toBe("| 품목 | 수량 |");
});
