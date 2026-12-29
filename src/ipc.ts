import { getCurrentWebview } from "@tauri-apps/api/webview";
import { invoke, Channel } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Block, Day, Group, Layout, Memo, Point } from "./model";
let drag = Promise.resolve();
/** "../images/m_1-1.jpg" → "image/jpeg" */
export function imageType(url: string) {
  const ext = url.split(".").pop()?.toLowerCase();
  return "image/" + (ext === "jpg" ? "jpeg" : ext);
}
export type Calendar = {
  days: { day: string; count: number; slots: number; titles?: string[] }[];
  undo: boolean;
  backups: string[];
};
/** at: text 안에서 찾은 말의 글자 위치 [시작, 끝). 같으면 표시할 곳이 없다(#10). */
export type Hit = { day: string; id: string; text: string; at?: [number, number] };
export type Answer = {
  answer: string | null;
  reason?: string;
  sources?: { id: string; day: string; title: string }[];
};
/** 판에 넣어 둔 다른 프로그램 창(FR-74). w·h는 원래 창 크기(픽셀). */
export type Docked = { id: string; title: string; w: number; h: number };
export type UpdateStatus = {
  version: string;
  ready: string | null;
  busy: boolean;
  message: string;
};
export type Prefs = {
  autoUpdate?: boolean;
  /** FR-74: 떠 있는 프로그램 창을 끌어 넣기. */
  dock?: boolean;
  root: string;
  boundary: number;
  idle: number;
  start: number;
  end: number;
  theme: string;
  startup: boolean;
  /** 빈 곳을 끌 때: 판 이동(pan) 또는 상자 선택(select). */
  drag: "pan" | "select";
  /** FR-70: 메모 글로 알림·시간표·체크리스트 제안. */
  hints?: boolean;
  /** FR-71·72: 아침에 오래 남은 할 일과 지난주 돌아보기. */
  morning?: boolean;
  aiBlock?: string[];
  /** 저장된 제외 글자를 읽지 못했다. 그동안 AI에 보내지 않는다. */
  aiBlockLost?: boolean;
};
/** FR-71·72 아침 확인(로컬). */
export type Todo = { id: string; memo: string; text: string };
export type Morning = {
  today: string;
  stale: (Todo & { days: number; editLock: boolean })[];
  week: {
    from: string;
    to: string;
    done: Todo[];
    left: Todo[];
    slots: { day: string; start: string; end: string; title: string; memo?: string }[];
  } | null;
};
/** 놓친 알림(FR-39)과 어제 메모가 간 곳(FR-22). */
export type Notices = {
  missed: { id: string; memo: string | null; day: string | null; at: string; text: string }[];
  moved: { day: string; count: number } | null;
};
export type AiKind = "off" | "api" | "codex" | "claude" | "gemini";
export type AiConfig = {
  kind: AiKind;
  tidyMinute?: number;
  url: string;
  model: string;
  ok: boolean;
  has_key?: boolean;
  where?: string;
  found?: Record<string, boolean>;
  default_model?: string;
  ms?: number;
  error?: string | null;
  /** 연결 확인이 실패했을 때: 실행한 프로그램과 그 프로그램이 남긴 마지막 오류 한 줄. */
  detail?: { exe?: string | null; said?: string };
};
export type Tidy = {
  action: "pin" | "remove_checked" | "merge" | "group" | "to_timetable";
  ids: string[];
  names?: string[];
  reason: string;
  title?: string;
  start?: string;
  end?: string;
  status: "open" | "accepted" | "rejected";
};
export type Suggestions = {
  day: string;
  from: string;
  closed: boolean;
  ready: boolean;
  items: Tidy[];
  busy?: boolean;
  failed?: boolean;
  sent?: number;
} | null;
export type Part = {
  kind: "todo" | "schedule" | "contact" | "note";
  title: string;
  md: string;
  start?: string;
  end?: string;
};
/** 저장이 막혀 옆 파일에 적어 둔 글. disk는 디스크에 있다고 확인한 글, maybe는 들어갔을 수도 있는 글. */
export type Unsaved = { disk: string; maybe: string[]; blocks: Block[]; md: string };
export const api = {
  hold: (id: string, value: Unsaved | null) => invoke<void>("hold_unsaved", { id, value }),
  unsaved: () => invoke<Record<string, Unsaved>>("unsaved"),
  /** 앱을 끄기 전에 할 일을 마쳤다. */
  left: () => invoke<void>("left"),
  ai: (value?: AiConfig, key?: string) =>
    invoke<AiConfig>("ai_settings", { value, key }),
  aiModels: (kind: AiKind, url: string, useKey: boolean) =>
    invoke<string[]>("ai_models", { kind, url, useKey }),
  aiTest: () => invoke<AiConfig>("ai_test"),
  /** Claude Code·Codex CLI의 로그인 창을 연다. */
  aiLogin: () => invoke<void>("ai_login"),
  suggestions: (manual = false) => invoke<Suggestions>("ai_suggestions", { manual }),
  tidy: (op: "apply" | "reject" | "undo" | "close", index?: number) =>
    invoke<Suggestions>("ai_tidy", { op, index }),
  split: (id: string) => invoke<Part[]>("ai_split", { id }),
  morning: (op: "get" | "quiet" | "close" | "week" = "get", id?: string) =>
    invoke<Morning>("morning", { op, id }),
  notices: (op: "get" | "seen" | "later" | "moved" = "get", id?: string, day?: string | null) =>
    invoke<Notices>("notices", { op, id, day }),
  /** FR-72: 지난주 돌아보기 요약(누를 때만). */
  week: () => invoke<string>("ai_week"),
  /** FR-69: 지난 메모에서 답 한 줄과 출처. */
  ask: (question: string) => invoke<Answer>("ai_ask", { question }),
  splitApply: (id: string, op: "apply" | "undo") =>
    invoke<string[]>("ai_split_apply", { id, op }),
  update: (manual = false) => invoke<UpdateStatus>("update_status", { manual }),
  installUpdate: (expected: string) => invoke<void>("install_update", { expected }),
  prefs: (value?: Partial<Prefs>) => invoke<Prefs>("preferences", { value }),
  folder: () => invoke<Prefs>("change_folder"),
  tray: (op: string) =>
    invoke<void>("tray_action", {
      op,
    }),
  slots: (day: string, blocks?: import("./model").Slot[]) =>
    invoke<import("./model").Slot[]>("timetable", { day, blocks }),
  isIdle: () => invoke<boolean>("is_idle"),
  awake: () => invoke("awake"),
  calendar: () => invoke<Calendar>("calendar"),
  /** 달력의 하루만. 판이 없는 날이면 null. */
  calendarDay: (day: string) => invoke<Calendar["days"][number] | null>("calendar_day", { day }),
  search: (query: string) => invoke<Hit[]>("search_all", { query }),
  archive: (op: string, day = "", id?: string) =>
    invoke<void>("archive_action", { op, day, id }),
  bodies: (day: string, ids: string[]) =>
    invoke<Memo[]>("bodies", { day, ids }),
  drop: (cb: (paths: string[], at: Point) => void) =>
    getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type === "drop")
        cb(payload.paths, {
          x: payload.position.x / devicePixelRatio,
          y: payload.position.y / devicePixelRatio,
        });
    }),
  path: (id: string) => invoke<string>("start_file_drag", { id }),
  open: (id: string) => invoke("open_file", { id }),
  openUrl: (url: string) => invoke<void>("open_url", { url }),
  dragFile: async (id: string) => {
    const path = await invoke<string>("start_file_drag", { id });
    const image =
      "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    return new Promise<{ result: string; cursorPos: Point }>(
      (resolve, reject) => {
        const onEvent = new Channel<{ result: string; cursorPos: Point }>(
          resolve,
        );
        invoke("plugin:drag|start_drag", {
          item: [path],
          image,
          onEvent,
          options: { mode: "copy" },
        }).catch(reject);
      },
    );
  },
  /** day: 그 자리로 옮긴 날. */
  view: (day: string, view: Day["view"]) => invoke("save_view", { day, view }),
  groups: (groups: Group[]) => invoke<void>("save_groups", { groups }),
  drag: (id: string, op: string, x = 0, y = 0, dx = 0, dy = 0) =>
    (drag = drag
      .catch(() => {})
      .then(() => invoke<void>("tear", { id, op, x, y, dx, dy }))),
  // 이미지는 바이트 그대로 주고받는다(숫자 배열 JSON·base64를 거치지 않는다).
  upload: async (id: string, file: Blob) =>
    invoke<string>("save_image", new Uint8Array(await file.arrayBuffer()), {
      headers: { "x-id": id },
    }),
  createImage: async (at: Point, file: Blob) =>
    invoke<Memo>("create_image", new Uint8Array(await file.arrayBuffer()), {
      headers: { "x-at": JSON.stringify(at) },
    }),
  imageBlob: async (id: string, url: string, day?: string) =>
    new Blob([await invoke<ArrayBuffer>("image", { id, url, day })], {
      type: imageType(url),
    }),
  /** blob: 주소. 다 쓰면 URL.revokeObjectURL로 놓아 준다. */
  image: async (id: string, url: string, day?: string) =>
    URL.createObjectURL(await api.imageBlob(id, url, day)),
  day: (day?: string) => invoke<Day>("load_day", { day }),
  /** 탐색기에서 복사한 파일들의 경로. Ctrl+V를 눌렀을 때만 읽는다. */
  dock: (op: string, value: object = {}) => invoke<Docked[]>("dock", { op, value }),
  clipboardFiles: () => invoke<string[]>("clipboard_files"),
  pasteSlide: (at: Point) => invoke<Memo | null>("paste_slide", { at }),
  copySlide: (id: string, day?: string) => invoke<void>("copy_slide", { id, day }),
  note: () => invoke<Memo>("load_day"),
  create: (at: Point, kind = "text", payload: unknown = "", source?: string) =>
    invoke<Memo>("create_memo", { at, kind, payload, source }),
  save: (m: Memo, blocks: Block[], md: string) =>
    invoke<Memo>("save_memo", { id: m.id, expected: m.md, blocks, md }),
  releaseSensitive: (id: string) => invoke<Memo>("release_sensitive", { id }),
  layout: (changes: ({ id: string } & Partial<Layout>)[]) =>
    invoke<void>("update_layout", { changes }),
  /** 모두 지우거나(되살리거나) 하나도 바꾸지 않는다. */
  remove: (ids: string[]) => invoke<void>("delete_memos", { ids }),
  restore: (ids: string[]) => invoke<void>("restore_memos", { ids }),
  control: (op: string) => invoke<boolean>("control", { op }),
  maximized: () => invoke<boolean>("maximized"),
  snap: () => invoke<void>("snap_layout"),
  regions: (rects: number[][]) => invoke("set_titlebar_regions", { rects }),
  metric: (name: string, value: number) => invoke("metric", { name, value }),
  on: <T>(event: string, cb: (v: T) => void) =>
    listen<T>(event, (e) => cb(e.payload)),
};
