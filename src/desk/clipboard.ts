import { pasteKind, sheetCells } from "../board/paste";
import { api } from "../ipc";
import { copyImage, imageOf, textOfMemos } from "../memo/clip";
import type { Memo, Point } from "../model";
import type { Desk } from "./desk";
import type { Memos } from "./memos";

const UNKNOWN = "붙여넣을 수 없는 파일이에요 · 파일로 저장한 뒤 넣어 주세요";
export const typing = (e: Event) => !!(e.target as Element)?.closest?.("input,textarea");

/** 슬라이드 메모 하나면 슬라이드(+그림), 이미지 메모 하나면 이미지, 아니면 고른 메모의 글. */
export async function copy(desk: Desk, ms: Memo[]) {
  const one = ms.length === 1 ? ms[0] : undefined;
  if (one?.slide)
    return api.copySlide(one.id).then(
      () => desk.say("슬라이드를 복사했어요 · PowerPoint에 붙여 넣으면 편집할 수 있어요"),
      (e) => desk.say(String(e)),
    );
  const url = one && imageOf(one);
  await (url
    ? api.imageBlob(one.id, url).then(copyImage)
    : navigator.clipboard.writeText(textOfMemos(ms))
  ).then(
    () => desk.say(url ? "이미지를 복사했어요" : "글을 복사했어요"),
    () => desk.say("복사하지 못했어요"),
  );
}

const copiedFiles = () => api.clipboardFiles().catch((): string[] => []);

type Clip = { at: Point; text: string; html: string; image?: File; hasFiles: boolean };
type Paster = (clip: Clip, desk: Desk, memos: Memos) => Promise<boolean>;
/** FR-73: PowerPoint 슬라이드면 원본까지 보관한다. 클립보드는 이 붙여넣기 때만 읽는다. */
const slide: Paster = async ({ at }, desk, memos) => {
  // 클립보드를 못 열어 슬라이드인지 모를 때도 브라우저가 준 글·이미지는 그대로 붙인다.
  const m = await api.pasteSlide(at).catch(() => null);
  if (!m) return false;
  memos.put(m);
  desk.select([m.id]);
  desk.say(`PowerPoint 슬라이드 ${m.slides ?? 1}장을 보관했어요`);
  return true;
};
/** 엑셀은 칸을 그림으로도 함께 준다. 고치고 찾을 수 있게 표나 글로 붙인다. */
const cells: Paster = async ({ at, html, text }, _, memos) => {
  const rows = sheetCells(html, text);
  if (!rows) return false;
  if (rows.length > 1 || rows[0].length > 1) await memos.sheet(at, rows);
  else await memos.create(at, pasteKind(rows[0][0]), rows[0][0]);
  return true;
};
/** 탐색기에서 복사한 파일. 하나도 못 넣었고 이미지가 있으면 이미지로 넘긴다. */
const files: Paster = async ({ at, text, image, hasFiles }, _, memos) => {
  if (!hasFiles || text) return false;
  const paths = await copiedFiles();
  return paths.length > 0 && ((await memos.files(paths, at)) > 0 || !image);
};
const image: Paster = async ({ at, image }, _, memos) => {
  if (!image) return false;
  memos.put(await api.createImage(at, image));
  return true;
};
const text: Paster = async ({ at, text, hasFiles }, desk, memos) => {
  if (text) await memos.create(at, pasteKind(text), text);
  else if (hasFiles) desk.say(UNKNOWN);
  return true;
};
/** 앞에서부터 물어보고, 붙인 것이 나오면 멈춘다. 새 형식은 여기에 한 줄을 더한다. */
const PASTERS = [slide, cells, files, image, text];

export async function paste(e: ClipboardEvent, desk: Desk, memos: Memos) {
  const data = e.clipboardData;
  if (desk.editing || typing(e) || desk.past || !data) return;
  e.preventDefault();
  const { x, y } = desk.mouse.current;
  // 클립보드 내용은 이 이벤트 안에서만 읽을 수 있어 먼저 모두 꺼낸다.
  const clip: Clip = {
    // 마우스를 움직이지 않고 이어 붙이면 앞 메모를 덮지 않게 비켜 놓는다.
    at: desk.clear(desk.point(x, y)),
    text: data.getData("text/plain"),
    html: data.getData("text/html"),
    image: Array.from(data.files).find((f) => f.type.startsWith("image/")),
    hasFiles: data.files.length > 0,
  };
  for (const paster of PASTERS) if (await paster(clip, desk, memos)) return;
}

/** 쓰고 있는 메모에 붙은 파일을 그 옆에 파일 메모로 놓는다. 맡을 메모면 true. */
export function takeBeside(id: string, desk: Desk, memos: Memos) {
  const m = desk.day?.memos.find((m) => m.id === id);
  if (!m || desk.past) return false;
  void copiedFiles().then((paths): unknown => (paths.length ? memos.files(paths, memos.beside(m)) : desk.say(UNKNOWN)));
  return true;
}
