import { api } from "../ipc";
import { Fragment, useState, type ReactNode } from "react";
import { Copy, Check } from "lucide-react";
import type { Block, Inline, Cell, Table } from "../model";

const content = (c: Cell) =>
  typeof c === "string" || Array.isArray(c) ? c : c.content;
function plain(c: string | Inline[] = []): string {
  return typeof c === "string"
    ? c
    : c.map((i) => i.text ?? plain(i.content)).join("");
}
export function textOf(blocks: Block[], gap = " "): string {
  return blocks
    .map((b) => {
      const c = b.content;
      const body =
        c && typeof c === "object" && !Array.isArray(c)
          ? c.rows
              .map((r) => r.cells.map((v) => plain(content(v))).join(gap))
              .join("\n")
          : plain(c);
      return body + (b.children?.length ? "\n" + textOf(b.children) : "");
    })
    .join("\n");
}
export function toggle(blocks: Block[], id: string): Block[] {
  return blocks.map((b) =>
    b.id === id && b.type === "checkListItem"
      ? { ...b, props: { ...b.props, checked: !b.props?.checked } }
      : b.children
        ? { ...b, children: toggle(b.children, id) }
        : b,
  );
}
// Preserve the existing Markdown of non-checkbox blocks.
export function markdown(blocks: Block[], md = "") {
  const states: boolean[] = [];
  function walk(bs: Block[]) {
    for (const b of bs) {
      if (b.type === "checkListItem") states.push(!!b.props?.checked);
      walk(b.children ?? []);
    }
  }
  walk(blocks);
  if (!md)
    return blocks
      .map(
        (b) =>
          (b.type === "checkListItem"
            ? "* [" + (b.props?.checked ? "x" : " ") + "] "
            : "") + textOf([b]),
      )
      .join("\n");
  let index = 0,
    fence = "";
  return md
    .split("\n")
    .map((line) => {
      const token = line.trimStart().match(/^(`{3,}|~{3,})/)?.[1];
      if (token) fence = fence === token ? "" : fence || token;
      return fence
        ? line
        : line.replace(
            /^(\s*[-*+] \[)[xX ]\]/,
            (_, a) => a + (states[index++] ? "x" : " ") + "]",
          );
    })
    .join("\n");
}
/** 누르면 기본 브라우저로 연다. 판의 끌기·선택은 링크에서 시작하지 않는다(Board의 down). */
export function Link({ href, children }: { href: string; children: ReactNode }) {
  return (
    <a
      className="link"
      href={href}
      title={href}
      onClick={(e) => {
        e.preventDefault();
        e.stopPropagation();
        api.openUrl(href).catch(() => {});
      }}
      onDoubleClick={(e) => e.stopPropagation()}
    >
      {children}
    </a>
  );
}
/** 글자가 하나도 없는 내용(빈 문단)인지. */
export function blank(c: string | Inline[] = []): boolean {
  if (typeof c === "string") return c === "";
  return c.every((i) => (i.text ?? "") === "" && blank(i.content));
}
function inline(c: string | Inline[] = []): ReactNode {
  if (typeof c === "string") return c;
  return c.map((i, n) => {
    const s = i.styles ?? {};
    let v: ReactNode = i.text ?? inline(i.content);
    if (s.bold) v = <strong>{v}</strong>;
    if (s.italic) v = <em>{v}</em>;
    if (s.strike) v = <s>{v}</s>;
    if (s.code) v = <code>{v}</code>;
    if (i.href) v = <Link href={i.href}>{v}</Link>;
    return <Fragment key={n}>{v}</Fragment>;
  });
}
type Props = {
  blocks: Block[];
  check?: (id: string) => void;
  images?: Record<string, string>;
  /** 이 블록들을 품은 블록의 종류. 바깥쪽부터. */
  within?: string[];
};
const BULLET = "bulletListItem";
/** 편집기와 같은 기호: 점 목록 바로 안은 ◦, 그보다 더 안은 ▪. */
function bullet(within: string[]) {
  if (within[within.length - 1] !== BULLET) return "•";
  return within.indexOf(BULLET) === within.length - 1 ? "◦" : "▪";
}
export function Blocks({ blocks, check, images, within = [] }: Props) {
  let number = 0;
  return (
    <>
      {blocks.map((b, j) => {
        const c = b.content,
          p = b.props ?? {};
        if (b.type !== "numberedListItem") number = 0;
        else number = number ? number + 1 : p.start || 1; // "3."으로 시작한 목록은 3부터
        let item: ReactNode;
        // 누른 자리를 편집기로 옮길 때 센다(caret.ts). 블록마다 하나씩 있어야 한다.
        const mark = { "data-block": "" };
        if (c && typeof c === "object" && !Array.isArray(c)) {
          item = (
            <div {...mark}>
              <Grid table={c} />
            </div>
          );
        } else {
          const v = inline(c);
          switch (b.type) {
            case "heading":
              item =
                p.level === 1 ? (
                  <h1 {...mark}>{v}</h1>
                ) : p.level === 2 ? (
                  <h2 {...mark}>{v}</h2>
                ) : (
                  <h3 {...mark}>{v}</h3>
                );
              break;
            case "checkListItem":
              item = (
                // 네모 칸만 체크다. 글까지 label이면 그 줄로는 메모를 끌거나 고칠 수 없다.
                <div className="task" {...mark}>
                  <label className="box">
                    <input
                      type="checkbox"
                      aria-label={textOf([{ ...b, children: [] }])}
                      checked={!!p.checked}
                      disabled={!check}
                      onChange={() => check?.(b.id!)}
                    />
                  </label>
                  <span>{v}</span>
                </div>
              );
              break;
            case "numberedListItem":
              item = (
                <div className="item" {...mark}>
                  <span className="mark">{number}.</span>
                  <span>{v}</span>
                </div>
              );
              break;
            case "bulletListItem":
              item = (
                <div className="item" {...mark}>
                  <span className="mark">{bullet(within)}</span>
                  <span>{v}</span>
                </div>
              );
              break;
            case "quote":
              item = <blockquote {...mark}>{v}</blockquote>;
              break;
            case "codeBlock":
              item = <Code text={plain(c as string | Inline[])}>{v}</Code>;
              break;
            case "image":
              item = images?.[p.url] ? (
                <img {...mark} src={images[p.url]} alt={p.caption ?? ""} />
              ) : (
                <span {...mark}>{p.caption || p.name}</span>
              );
              break;
            default:
              // 빈 줄(빈 문단)도 한 줄 높이를 차지해야 편집할 때와 같은 줄바꿈이 보인다.
              item = <div {...mark}>{blank(c) ? <br /> : v}</div>;
          }
        }
        return (
          <Fragment key={b.id ?? j}>
            {item}
            {!!b.children?.length && (
              <div className="nested">
                <Blocks blocks={b.children} check={check} images={images} within={[...within, b.type]} />
              </div>
            )}
          </Fragment>
        );
      })}
    </>
  );
}

/** 표. 편집기와 같은 짜임(tableWrapper, colgroup)이라 blocks.css의 한 규칙이 둘 다 그린다. */
function Grid({ table }: { table: Table }) {
  const { rows, headerRows = 0, headerCols = 0, columnWidths = [] } = table;
  return (
    <div className="tableWrapper">
      <table>
        <colgroup>
          {columnWidths.map((w, i) => (
            <col key={i} style={w ? { width: w } : undefined} />
          ))}
        </colgroup>
        <tbody>
          {rows.map((r, k) => (
            <tr key={k}>
              {r.cells.map((v, i) => {
                const Tag = k < headerRows || i < headerCols ? "th" : "td";
                const p = (typeof v === "object" && !Array.isArray(v) && v.props) || {};
                return (
                  <Tag
                    key={i}
                    colSpan={p.colspan}
                    rowSpan={p.rowspan}
                    data-fixed={columnWidths[i] ? "" : undefined}
                    data-text-alignment={p.textAlignment}
                  >
                    <p>{inline(content(v))}</p>
                  </Tag>
                );
              })}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/** 코드 블록. 마우스를 올리면 오른쪽 위에 복사 버튼이 뜬다. */
function Code({ text, children }: { text: string; children: ReactNode }) {
  const [done, setDone] = useState(false);
  return (
    <div className="code" data-block="">
      <pre>{children}</pre>
      <button
        className="copy"
        aria-label="코드 복사"
        title="복사"
        onPointerDown={(e) => e.stopPropagation()}
        onDoubleClick={(e) => e.stopPropagation()}
        onClick={(e) => {
          e.stopPropagation();
          void navigator.clipboard.writeText(text).then(() => {
            setDone(true);
            setTimeout(() => setDone(false), 1200);
          });
        }}
      >
        {done ? <Check size={14} /> : <Copy size={14} />}
      </button>
    </div>
  );
}
