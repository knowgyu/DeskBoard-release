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
