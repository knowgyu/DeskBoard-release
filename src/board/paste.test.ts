import { test, expect } from "vitest";
import { pasteKind } from "./paste";
test("FR11_paste", () => {
  expect(pasteKind("http://example.org")).toBe("link");
  expect(pasteKind("주소 https://example.org")).toBe("text");
  expect(pasteKind("javascript:test")).toBe("text");
  expect(pasteKind("", true)).toBe("image");
});
