import { expect, test } from "vitest";
import { imageOf } from "./clip";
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
