import { test, expect } from "vitest";
import { pasteKind, sheetCells, sheetWidth } from "./paste";
test("FR11_paste", () => {
  expect(pasteKind("http://example.org")).toBe("link");
  expect(pasteKind("주소 https://example.org")).toBe("text");
  expect(pasteKind("javascript:test")).toBe("text");
  expect(pasteKind("", true)).toBe("image");
});
const xl = "<html><head><meta name=ProgId content=Excel.Sheet></head>";
test("FR11_excel_cells", () => {
  expect(sheetCells(xl, "품목\t수량\r\n볼펜\t10\r\n")).toEqual([["품목", "수량"], ["볼펜", "10"]]);
  expect(sheetCells(xl, "23500\r\n")).toEqual([["23500"]]);
  expect(sheetCells(xl, '"줄1\n줄 ""2"""\t수량\r\n볼펜\t10\r\n')).toEqual([['줄1 줄 "2"', "수량"], ["볼펜", "10"]]);
  expect(sheetCells(xl, '"그대로"\t"반만\r\n')).toEqual([['"그대로"', '"반만']]);
  expect(sheetCells(xl, "a\t\t\r\n\t\t\r\nb\tc\t\r\n\t\t\r\n")).toEqual([["a", ""], ["", ""], ["b", "c"]]);
});
test("FR11_not_a_sheet", () => {
  expect(sheetCells("<html><meta name=ProgId content=Word.Document>", "가\t나\r\n")).toBeUndefined();
  expect(sheetCells("", "가\t나")).toBeUndefined();
  expect(sheetCells(xl, "")).toBeUndefined();
  expect(sheetCells(xl, "\t\r\n\t\r\n")).toBeUndefined();
  expect(sheetCells(xl, "a\tb\tc\r\n".repeat(201))).toBeUndefined();
  expect(sheetWidth([["1"]])).toBe(240);
  expect(sheetWidth([Array(20).fill("긴 제목 열")])).toBe(640);
});
