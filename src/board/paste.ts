export function pasteKind(text: string, image = false) {
  if (image) return "image";
  return /^https?:\/\/\S+$/i.test(text.trim()) && URL.canParse(text.trim())
    ? "link"
    : "text";
}

/** 표로 만들 칸 수의 상한. 더 크면 판이 무거워져 전처럼 그림(없으면 글)으로 붙인다. */
const MAX = 600;
/** 엑셀·구글 시트에서 복사한 칸들. 그 밖의 복사(워드, 웹)나 너무 큰 표면 undefined. */
export function sheetCells(html: string, text: string): string[][] | undefined {
  if (!/Excel\.Sheet|google-sheets-html-origin/i.test(html.slice(0, 4000)) || !text.trim()) return;
  const rows: string[][] = [[]];
  // 칸 안에 줄바꿈이 있으면 엑셀이 그 칸을 따옴표로 싼다. 그 밖의 따옴표는 글자 그대로다.
  const cell = /"((?:[^"]|"")*)"(?=\t|\r?\n|$)|[^\t\r\n]*/y;
  let i = 0;
  for (;;) {
    cell.lastIndex = i;
    const m = cell.exec(text)!;
    const quoted = m[1] !== undefined && /[\t\n]/.test(m[1]);
    rows.at(-1)!.push((quoted ? m[1].replace(/""/g, '"') : m[0]).replace(/\s+/g, " ").trim());
    i = cell.lastIndex;
    if (i >= text.length) break;
    if (text[i] === "\t") i++;
    else {
      i += text.startsWith("\r\n", i) ? 2 : 1;
      if (i >= text.length) break;
      rows.push([]);
    }
  }
  // 열이나 행을 통째로 고르면 딸려 오는 빈 끝을 뺀다.
  while (rows.length > 1 && rows.at(-1)!.every((c) => !c)) rows.pop();
  const w = Math.max(...rows.map((r) => r.reduce((n, c, k) => (c ? k + 1 : n), 0)));
  if (!w || w * rows.length > MAX) return;
  return rows.map((r) => Array.from({ length: w }, (_, k) => r[k] ?? ""));
}
/** 표가 잘리지 않을 메모 폭(한글은 두 칸으로 센다). */
export function sheetWidth(rows: string[][]) {
  const size = (s: string) => [...s].reduce((n, c) => n + (c > "\u00ff" ? 14 : 8), 0);
  const wide = rows[0].reduce((n, _, k) => n + Math.max(56, Math.min(200, Math.max(...rows.map((r) => size(r[k])))) + 21), 0);
  return Math.min(640, Math.max(240, wide + 68));
}
