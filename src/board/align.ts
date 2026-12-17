export const modes = {
  left: "왼쪽",
  center: "가로 가운데",
  right: "오른쪽",
  top: "위쪽",
  middle: "세로 가운데",
  bottom: "아래쪽",
  width: "같은 너비",
  height: "같은 높이",
  grid: "바둑판",
  across: "가로 간격 균등",
  down: "세로 간격 균등",
};
export type Mode = keyof typeof modes;
type Box = {
  id: string;
  x: number;
  y: number;
  w: number;
  h: number;
  editLock?: boolean;
};
type Change = Pick<Box, "id"> & Partial<Pick<Box, "x" | "y" | "w" | "h">>;

/** 판 좌표 기준. 정렬할 축만 바꿔 자동 높이를 보존한다. */
export function align(input: Box[], mode: Mode): Change[] {
  const boxes = input.filter((b) => !b.editLock);
  const n = boxes.length;
  if (n < 2) return [];
  const x = Math.min(...boxes.map((b) => b.x)),
    y = Math.min(...boxes.map((b) => b.y));
  const endX = Math.max(...boxes.map((b) => b.x + b.w)),
    endY = Math.max(...boxes.map((b) => b.y + b.h));
  const w = Math.max(...boxes.map((b) => b.w)),
    h = Math.max(...boxes.map((b) => b.h));
  if (mode === "across" || mode === "down") {
    if (n < 3) return [];
    const horizontal = mode === "across";
    const axis = horizontal ? "x" : "y",
      size = horizontal ? "w" : "h";
    let pos = horizontal ? x : y;
    const gap = Math.max(
      0,
      ((horizontal ? endX : endY) -
        pos -
        boxes.reduce((sum, b) => sum + b[size], 0)) /
        (n - 1),
    );
    return boxes
      .sort((a, b) => a[axis] - b[axis])
      .map((b) => {
        const change = { id: b.id, [axis]: pos };
        pos += b[size] + gap;
        return change;
      });
  }
  const columns = Math.ceil(Math.sqrt(n));
  if (mode === "grid") boxes.sort((a, b) => a.y - b.y || a.x - b.x);
  return boxes.map((b, i) => {
    const id = b.id;
    switch (mode) {
      case "left":
        return { id, x };
      case "right":
        return { id, x: endX - b.w };
      case "center":
        return { id, x: (x + endX - b.w) / 2 };
      case "top":
        return { id, y };
      case "bottom":
        return { id, y: endY - b.h };
      case "middle":
        return { id, y: (y + endY - b.h) / 2 };
      case "width":
        return { id, w };
      case "height":
        return { id, h: Math.min(2400, Math.max(64, h)) };
      case "grid":
        return {
          id,
          x: x + (i % columns) * (w + 24),
          y: y + Math.floor(i / columns) * (h + 24),
        };
    }
  });
}
