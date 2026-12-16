import type { Memo } from "../model";

/** 메모 안 첫 이미지 블록 주소. 글 메모에 붙여 넣은 이미지도 찾는다. */
export function imageOf(m: Memo): string | undefined {
  if (m.kind === "file" || m.kind === "link") return;
  const walk = (bs: Memo["blocks"]): string | undefined => {
    for (const b of bs) {
      if (b.type === "image" && b.props?.url) return b.props.url;
      const inner = b.children && walk(b.children);
      if (inner) return inner;
    }
  };
  return walk(m.blocks);
}

/** 이미지를 PNG로 클립보드에 넣는다(클립보드는 PNG만 받는다). */
export async function copyImage(src: string) {
  // data: 주소를 직접 푼다(CSP가 fetch로 data:를 읽는 것을 막는다).
  const [head, body] = src.split(",", 2);
  const type = head.slice(5).split(";")[0] || "image/png";
  const blob = new Blob([Uint8Array.from(atob(body), (c) => c.charCodeAt(0))], { type });
  let png = blob;
  if (blob.type !== "image/png") {
    const bmp = await createImageBitmap(blob);
    const canvas = new OffscreenCanvas(bmp.width, bmp.height);
    canvas.getContext("2d")!.drawImage(bmp, 0, 0);
    png = await canvas.convertToBlob({ type: "image/png" });
  }
  await navigator.clipboard.write([new ClipboardItem({ "image/png": png })]);
}

/** 고른 메모들을 글로 복사한다. 링크 메모는 주소, 파일 메모는 경로. */
export function textOfMemos(ms: Memo[]) {
  return ms
    .map((m) => (m.kind === "link" ? m.url : m.file ? m.file.path : m.md)?.trim())
    .filter(Boolean)
    .join("\n\n");
}
