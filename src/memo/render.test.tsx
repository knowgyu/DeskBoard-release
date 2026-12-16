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
