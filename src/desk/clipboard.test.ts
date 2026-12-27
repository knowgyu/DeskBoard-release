import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Memo } from "../model";
import type { Desk } from "./desk";
import type { Memos } from "./memos";

const { api } = vi.hoisted(() => ({
  api: { pasteSlide: vi.fn(), clipboardFiles: vi.fn(), createImage: vi.fn(), copySlide: vi.fn(), imageBlob: vi.fn() },
}));
vi.mock("../ipc", () => ({ api }));
import { copy, paste, takeBeside } from "./clipboard";

const EXCEL = '<html><meta name=ProgId content=Excel.Sheet><table></table></html>';
const png = { type: "image/png" } as File;
let log: string[];
let desk: Desk;
let memos: Memos;
beforeEach(() => {
  log = [];
  vi.resetAllMocks();
  api.pasteSlide.mockResolvedValue(null);
  api.clipboardFiles.mockResolvedValue([]);
  api.createImage.mockResolvedValue({ id: "그림" });
  desk = {
    day: { memos: [{ id: "a", x: 0, y: 0, w: 240 }] },
    mouse: { current: { x: 10, y: 20 } },
    point: (x: number, y: number) => ({ x, y }),
    clear: (p: unknown) => p,
    select: (ids: string[]) => log.push("고름 " + ids),
    say: (t: string) => log.push("말 " + t),
  } as unknown as Desk;
  memos = {
    put: (m: Memo) => log.push("올림 " + m.id),
    sheet: async (_: unknown, rows: string[][]) => log.push("표 " + JSON.stringify(rows)),
    create: async (_: unknown, kind: string, text: string) => log.push(kind + " " + text),
    files: async (paths: string[]) => (log.push("파일 " + paths), paths.filter((p) => p !== "폴더").length),
    beside: () => ({ x: 264, y: 0 }),
  } as unknown as Memos;
});
afterEach(() => vi.unstubAllGlobals());

async function put(o: { text?: string; html?: string; files?: File[] }, on: Partial<Desk> = {}) {
  const preventDefault = vi.fn();
  const data = { files: o.files ?? [], getData: (t: string) => (t === "text/html" ? o.html : o.text) ?? "" };
  await paste({ clipboardData: data, target: null, preventDefault } as unknown as ClipboardEvent, { ...desk, ...on }, memos);
  return preventDefault.mock.calls.length > 0;
}

test("FR73_슬라이드가_글과_그림보다_먼저다", async () => {
  api.pasteSlide.mockResolvedValue({ id: "s", slides: 2 });
  await put({ text: "제목", files: [png] });
  expect(log).toEqual(["올림 s", "고름 s", "말 PowerPoint 슬라이드 2장을 보관했어요"]);
});
test("FR73_클립보드를_못_열어도_글은_붙는다", async () => {
  api.pasteSlide.mockRejectedValue("사용 중");
  await put({ text: "그냥 글" });
  expect(log).toEqual(["text 그냥 글"]);
});
test("FR11_엑셀_칸은_그림이_있어도_표_한_칸은_글", async () => {
  await put({ html: EXCEL, text: "품목\t수량\r\n볼펜\t10\r\n", files: [png] });
  await put({ html: EXCEL, text: "23500\r\n", files: [png] });
  expect(log).toEqual(['표 [["품목","수량"],["볼펜","10"]]', "text 23500"]);
});
test("FR11_탐색기_파일은_파일_메모", async () => {
  api.clipboardFiles.mockResolvedValue(["a.pdf", "b.xlsx"]);
  await put({ files: [{ type: "" } as File] });
  expect(log).toEqual(["파일 a.pdf,b.xlsx"]);
});
test("FR11_하나도_못_넣은_파일은_그림이_있을_때만_그림으로", async () => {
  api.clipboardFiles.mockResolvedValue(["폴더"]);
  await put({ files: [png] });
  await put({ files: [{ type: "" } as File] });
  expect(log).toEqual(["파일 폴더", "올림 그림", "파일 폴더"]);
});
test("FR11_캡처는_그림_주소는_링크_모르는_것은_알린다", async () => {
  await put({ files: [png] });
  await put({ text: "https://example.com" });
  await put({ files: [{ type: "" } as File] });
  await put({});
  expect(log).toEqual(["올림 그림", "link https://example.com", "말 붙여넣을 수 없는 파일이에요 · 파일로 저장한 뒤 넣어 주세요"]);
});
test("쓰는_중이거나_지난_판이면_붙이지_않는다", async () => {
  expect(await put({ text: "글" }, { editing: { id: "a", start: 0 } })).toBe(false);
  expect(await put({ text: "글" }, { past: true })).toBe(false);
  expect(log).toEqual([]);
  expect(api.pasteSlide).not.toHaveBeenCalled();
});
test("쓰던_메모_옆에_파일을_놓는다", async () => {
  api.clipboardFiles.mockResolvedValue(["a.pdf"]);
  expect(takeBeside("a", desk, memos)).toBe(true);
  expect(takeBeside("없는 메모", desk, memos)).toBe(false);
  expect(takeBeside("a", { ...desk, past: true } as Desk, memos)).toBe(false);
  await vi.waitFor(() => expect(log).toEqual(["파일 a.pdf"]));
});
test("복사는_슬라이드_그림_글을_가린다", async () => {
  const written: string[] = [];
  vi.stubGlobal("ClipboardItem", class { constructor(public o: object) {} });
  vi.stubGlobal("navigator", { clipboard: {
    writeText: async (t: string) => void written.push(t),
    write: async ([i]: { o: object }[]) => void written.push(Object.keys(i.o).join()),
  } });
  api.copySlide.mockResolvedValue(undefined);
  api.imageBlob.mockResolvedValue({ type: "image/png" });
  const image = [{ type: "image", props: { url: "../images/a.png" } }];
  const slide = { id: "s", kind: "image", slide: "sha256:0", blocks: image, md: "" } as unknown as Memo;
  const picture = { id: "p", kind: "image", blocks: image, md: "" } as unknown as Memo;
  const note = { id: "n", kind: "text", blocks: [], md: "글" } as unknown as Memo;
  await copy(desk, [slide]);
  await copy(desk, [picture]);
  await copy(desk, [note, { ...note, md: "둘" }]);
  expect(api.copySlide).toHaveBeenCalledWith("s");
  expect(api.imageBlob).toHaveBeenCalledWith("p", "../images/a.png");
  expect(written).toEqual(["image/png", "글\n\n둘"]);
  api.copySlide.mockRejectedValue("원본이 없어요");
  await copy(desk, [slide]);
  expect(log.at(-1)).toBe("말 원본이 없어요");
});
