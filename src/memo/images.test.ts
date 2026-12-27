import { expect, test, vi } from "vitest";
import { createBlobs, storedImages } from "./images";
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

test("편집을 끝내기 전후에 온 이미지 주소를 모두 놓아 준다", () => {
  const off = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {});
  const mine = createBlobs();
  const next = createBlobs();
  expect(mine.keep("blob:1")).toBe("blob:1");
  expect(next.keep("blob:다시 연 편집기")).toBe("blob:다시 연 편집기");
  expect(off).not.toHaveBeenCalled();
  mine.release();
  expect(mine.keep("blob:2")).toBe("");
  expect(off.mock.calls.flat()).toEqual(["blob:1", "blob:2"]);
  off.mockRestore();
});

test("확장자로 이미지 형식을 정한다", () => {
  expect(imageType("../images/m_1-1.jpg")).toBe("image/jpeg");
  expect(imageType("../images/m_1-1.PNG")).toBe("image/png");
  expect(imageType("../images/m_1-1.webp")).toBe("image/webp");
});
