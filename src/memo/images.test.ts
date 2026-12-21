import { expect, test } from "vitest";
import { storedImages } from "./images";
import { imageType } from "../ipc";
import type { Memo } from "../model";

test("저장된 이미지만, 중첩 블록까지 찾는다", () => {
  const blocks = [
    { type: "image", props: { url: "../images/m_1-1.png" } },
    { type: "image", props: { url: "https://example.org/a.png" } },
    { type: "paragraph", content: "글", children: [{ type: "image", props: { url: "../images/m_1-2.jpg" } }] },
  ] as unknown as Memo["blocks"];
  expect([...storedImages(blocks)]).toEqual(["../images/m_1-1.png", "../images/m_1-2.jpg"]);
});

test("확장자로 이미지 형식을 정한다", () => {
  expect(imageType("../images/m_1-1.jpg")).toBe("image/jpeg");
  expect(imageType("../images/m_1-1.PNG")).toBe("image/png");
  expect(imageType("../images/m_1-1.webp")).toBe("image/webp");
});
