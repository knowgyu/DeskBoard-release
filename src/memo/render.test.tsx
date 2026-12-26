import { expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { Blocks, toggle, textOf, markdown } from "./render";
const list = [
  {
    id: "1",
    type: "checkListItem",
    props: { checked: false },
    content: "할 일",
    children: [{ type: "paragraph", content: "참고" }],
  },
];
test("FR02_체크_하위_블록_보존", () => {
  const next = toggle(list, "1");
  expect(next[0].props?.checked).toBe(true);
  expect(textOf(next)).toContain("참고");
  expect(list[0].props.checked).toBe(false);
  expect(markdown(next)).toContain("[x] 할 일");
});
test("FR02_서식_정적_그리기", () => {
  const html = renderToStaticMarkup(
    <Blocks
      blocks={[
        ...list,
        { type: "heading", props: { level: 2 }, content: "제목" },
        {
          type: "paragraph",
          content: [{ type: "text", text: "본문", styles: { bold: true } }],
        },
        { type: "unknown", content: "기타" },
      ]}
    />,
  );
  for (const str of ["checkbox", "<h2", "<strong", "본문", "기타"])
    expect(html).toContain(str);
});
test("NFR06_외부_이미지_요청_차단", () => {
  expect(
    renderToStaticMarkup(
      <Blocks
        blocks={[
          { type: "image", props: { url: "https://example.org/a.png" } },
        ]}
      />,
    ),
  ).not.toContain("https:");
});
test("빈_줄은_한_줄_높이로_보인다", () => {
  const html = renderToStaticMarkup(
    <Blocks
      blocks={[
        { type: "paragraph", content: [{ type: "text", text: "첫 줄", styles: {} }] },
        { type: "paragraph", content: [] },
        { type: "paragraph", content: "" },
        { type: "paragraph", content: [{ type: "text", text: "넷째 줄", styles: {} }] },
      ]}
    />,
  );
  expect(html.match(/<br\/>/g)?.length).toBe(2);
});
test("FR02_체크는_네모_칸만_누르고_글은_label_밖에_있다", () => {
  const html = renderToStaticMarkup(<Blocks blocks={list} check={() => {}} />);
  expect(html).toMatch(/<label[^>]*><input[^>]*aria-label="할 일"[^>]*\/><\/label><span>할 일<\/span>/);
});
test("FR02_그린_블록마다_자리_표시가_하나씩_있다", () => {
  const blocks = [
    ...list,
    ...["heading", "quote", "codeBlock", "bulletListItem", "numberedListItem", "paragraph"].map((type) => ({ type, content: "글" })),
    { type: "image", props: { url: "../images/a.png", name: "a.png" } },
    { type: "table", content: { type: "tableContent", rows: [{ cells: ["가", "나"] }] } },
  ] as Parameters<typeof Blocks>[0]["blocks"];
  // 편집기는 하위 블록까지 앞에서부터 센 차례로 같은 블록을 찾는다.
  expect(renderToStaticMarkup(<Blocks blocks={blocks} />).match(/data-block/g)?.length).toBe(blocks.length + 1);
});
test("FR02_안쪽_목록_기호와_번호는_편집기와_같다", () => {
  const li = (type: string, children: unknown[] = [], props = {}) => ({ type, content: "글", props, children });
  const blocks = [
    li("bulletListItem", [li("bulletListItem", [li("bulletListItem", [li("bulletListItem")])]), li("checkListItem", [li("bulletListItem")])]),
    li("paragraph", [li("bulletListItem", [li("bulletListItem")])]),
    li("numberedListItem", [li("numberedListItem")], { start: 3 }),
    li("numberedListItem", [li("bulletListItem")]),
  ] as Parameters<typeof Blocks>[0]["blocks"];
  const html = renderToStaticMarkup(<Blocks blocks={blocks} />);
  expect(Array.from(html.matchAll(/class="mark">([^<]+)</g), (m) => m[1])).toEqual(["•", "◦", "▪", "▪", "•", "•", "◦", "3.", "1.", "4.", "•"]);
});
test("FR02_표는_머리글과_합친_칸과_정한_너비를_그린다", () => {
  const cell = (text: string, props = {}) => ({ type: "tableCell", content: [{ type: "text", text }], props });
  const table = { type: "tableContent", headerRows: 1, columnWidths: [60, undefined], rows: [{ cells: [cell("머리", { colspan: 2, textAlignment: "right" })] }, { cells: ["가", "나"] }] };
  const html = renderToStaticMarkup(<Blocks blocks={[{ type: "table", content: table }]} />);
  expect(html).toContain('<col style="width:60px"/><col/>');
  expect(html).toMatch(/<th colSpan="2"[^>]*data-text-alignment="right"><p>머리<\/p><\/th>/i);
  expect(html.match(/<td/g)?.length).toBe(2);
});
