export type Inline = {
  type?: string;
  text?: string;
  styles?: Record<string, boolean | string>;
  href?: string;
  content?: Inline[];
};
export type Cell =
  | string
  | Inline[]
  | { content: Inline[]; props?: { colspan?: number; rowspan?: number; textAlignment?: string } };
export type Table = {
  rows: { cells: Cell[] }[];
  headerRows?: number;
  headerCols?: number;
  /** 끌어서 정한 칸 너비. 정하지 않은 칸은 비어 있다. */
  columnWidths?: (number | null | undefined)[];
};
export type Block = {
  id?: string;
  type: string;
  props?: Record<string, any>;
  content?: string | Inline[] | Table;
  children?: Block[];
};
export const colors = [
  "white",
  "yellow",
  "green",
  "blue",
  "pink",
  "purple",
  "orange",
  "gray",
] as const;
export type Point = { x: number; y: number };
export type Layout = Point & {
  w: number;
  h: number | null;
  z: number;
  color: (typeof colors)[number];
  pinned: boolean;
  locked: boolean;
  lockedBy?: "user" | "auto";
  editLock?: boolean;
  carried: boolean;
  torn: null | (Point & { monitor: string; collapsed: boolean });
  asked?: string[];
  pasted?: boolean;
  /** FR-73: PowerPoint 슬라이드 원본(`<id>.pptclip`)의 해시와 장수. */
  slide?: string;
  slides?: number;
  alarm: null | { at: string; fired: boolean };
  /** 묶음 id(판의 groups). */
  group?: string | null;
};
/** 판 위의 묶음: 이름과 색. 어느 메모가 들어 있는지는 메모의 group 값이다. */
export type Group = { collapsed?: boolean; id: string; title: string; color: (typeof colors)[number] };
export type Memo = Layout & {
  id: string;
  home: string;
  kind: "text" | "link" | "image" | "file";
  blocks: Block[];
  md: string;
  md_changed: boolean;
  /** `.md` 파일이 없어졌다. 블록은 남아 있다. */
  md_missing?: boolean;
  edited: string;
  created: string;
  url?: string;
  file?: { path: string; name: string; size: number };
};
export type Day = {
  day: string;
  memos: Memo[];
  view: Point & { zoom: number };
  today: string;
  groups?: Group[];
};

export type Slot = {
  id: string;
  start: string;
  end: string;
  title: string;
  memo: string | null;
  alert: boolean;
  fired?: boolean;
  missed?: boolean;
  snooze?: number | null;
};
