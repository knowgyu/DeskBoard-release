import { api, type Unsaved } from "../ipc";
import type { Block, Memo } from "../model";

/** 다시 해도 안 되는 실패. 나머지는 잠깐 막힌 것으로 보고 다시 한다. */
const FINAL = /밖에서 고친|편집 잠금|보드에 없는|지운 메모/;
const CONFLICT = /밖에서 고친/;
const DELETED = /지운 메모/;
const GONE = /보드에 없는/;
export const RETRYING = "저장하지 못했어요 · 계속 다시 시도할게요";
export const MOVED = "제자리에 저장할 수 없어 쓰던 글을 새 메모로 남겼어요";
const WAITS = [500, 1000, 2000, 5000, 10000, 30000];

/** typed: 손으로 친 글. 다시 만들 수 없으니 제자리에 못 넣으면 새 메모로 남긴다. */
type Want = { memo: Memo; blocks: Block[]; md: string; typed?: boolean };
type Entry = {
  /** 디스크에 있다고 확인한 글. 화면의 글이 아니라 이것을 기준으로 저장해야 한 번 막힌 뒤에도 이어진다. */
  disk: string;
  /** 실패했지만 디스크에는 들어갔을 수도 있는 글(복구 기록만 남고 멈춘 경우). */
  maybe: string[];
  /** 아직 디스크에 없는 가장 새 글. */
  want?: Want;
  /** 막힌 글을 옆 파일에 적어 두었다. */
  held?: boolean;
  /** 지운 메모의 글. 되살리면 저장한다. */
  parked?: boolean;
  busy: number;
  tail: Promise<unknown>;
  tries: number;
  timer?: ReturnType<typeof setTimeout>;
};
type Doors = {
  send: (m: Memo, blocks: Block[], md: string) => Promise<Memo>;
  /** 막힌 글을 옆 파일에 적는다(null이면 지운다). 앱이 꺼져도 다음에 켤 때 이어서 저장한다. */
  hold: (id: string, value: Unsaved | null) => Promise<unknown>;
};

/** 메모 글 저장을 메모마다 차례로 하고, 잠깐 막힌 저장은 될 때까지 다시 한다. */
export function createKeeper({ send, hold }: Doors) {
  const entries = new Map<string, Entry>();
  const listeners = new Set<() => void>();
  /** 제자리에 저장할 수 없게 된 글을 새 메모로 남기는 일. 판 창만 안다. */
  let rescue: ((w: Want, into?: Memo) => Promise<Memo>) | undefined;
  let redraw = () => {};
  /** 새 메모로 남긴 뒤에도 편집기에서 이어 치는 글은 그 새 메모로 간다. md는 거기까지 남긴 글. */
  const moved = new Map<string, { to: Memo; md: string }>();
  let holding: Promise<unknown> = Promise.resolve();
  const note = (id: string, e: Entry) => {
    const w = e.want;
    if (!w && !e.held) return;
    e.held = !!w;
    const value = w ? { disk: e.disk, maybe: e.maybe, blocks: w.blocks, md: w.md } : null;
    // 이것마저 못 쓰면(디스크가 가득 참) 켜 둔 동안 다시 하는 수밖에 없다.
    holding = holding.then(() => hold(id, value)).catch(() => {});
  };
  function calm(e: Entry) {
    const failed = e.tries > 0;
    e.tries = 0;
    if (failed && ![...entries.values()].some((o) => o.tries)) listeners.forEach((f) => f());
  }

  async function attempt(id: string, e: Entry, w: Want) {
    clearTimeout(e.timer);
    e.parked = false;
    const write = (md: string) => send({ ...w.memo, md }, w.blocks, w.md);
    const settle = () => {
      if (e.want === w) e.want = undefined;
      note(id, e);
    };
    try {
      const saved = await write(e.disk).catch(async (err) => {
        if (!CONFLICT.test(String(err))) throw err;
        for (const md of e.maybe) {
          const r = await write(md).catch((again) => {
            if (!CONFLICT.test(String(again))) throw again;
          });
          if (r) return r;
        }
        throw err;
      });
      Object.assign(e, { disk: saved.md, maybe: [] });
      calm(e);
      settle();
      return saved;
    } catch (err) {
      const why = String(err);
      if (DELETED.test(why)) {
        e.parked = true;
        calm(e);
        note(id, e);
        throw err;
      }
      // 화면에만 있던 글이 갈 곳을 잃었다. 새 메모로 남긴다. 그것도 안 되면 다시 해 본다.
      const homeless = GONE.test(why) || (FINAL.test(why) && (e.maybe.length > 0 || !!w.typed));
      if (homeless && rescue && e.want === w) {
        const last = moved.get(id);
        const to = await rescue(w, last?.md === w.memo.md ? last.to : undefined).catch(() => undefined);
        if (to) {
          moved.set(id, { to, md: w.md });
          calm(e);
          settle();
          // 기다리는 글을 비운 뒤에 그려야 원래 메모가 디스크의 글로 보인다.
          redraw();
          throw MOVED;
        }
      } else if (FINAL.test(why) && !homeless) {
        calm(e);
        settle();
        throw err;
      }
      if (!e.maybe.includes(w.md)) e.maybe.unshift(w.md);
      e.timer = setTimeout(() => again(id), WAITS[Math.min(e.tries++, WAITS.length - 1)]);
      note(id, e);
      throw RETRYING;
    }
  }
  function again(id: string) {
    const w = entries.get(id)?.want;
    // 새 메모로 남긴 것은 사용자가 알아야 한다. 다시 막힌 것은 이미 알렸다.
    if (w) void save(w.memo, w.blocks, w.md, w.typed).catch((e) => void (e === MOVED && Promise.reject(e)));
  }
  function save(memo: Memo, blocks: Block[], md: string, typed?: boolean): Promise<Memo> {
    const { id } = memo;
    let e = entries.get(id);
    if (!e) entries.set(id, (e = { disk: memo.md, maybe: [], busy: 0, tail: Promise.resolve(), tries: 0 }));
    const entry = e;
    const want = (entry.want = { memo, blocks, md, typed });
    entry.busy++;
    const done = entry.tail
      .then(() => attempt(id, entry, want))
      .finally(() => {
        if (!--entry.busy && !entry.want) entries.delete(id);
      });
    entry.tail = done.catch(() => {});
    // 줄 세우느라 done에는 이미 catch가 붙었다. 새 약속을 줘야 부른 쪽이 안 받은 실패가 안내로 뜬다.
    return done.then((m) => m);
  }
  return {
    save,
    /** 아직 디스크에 없는 글. 판을 다시 불러와도 화면에서 사라지지 않게 덮어 보인다. */
    unsaved: (id: string): { blocks: Block[]; md: string } | undefined => {
      const w = entries.get(id)?.want;
      return w && { blocks: w.blocks, md: w.md };
    },
    /** 막혔던 저장이 모두 끝났을 때. */
    onRecovered(f: () => void) {
      listeners.add(f);
      return () => void listeners.delete(f);
    },
    onHomeless: (f: (w: Want, into?: Memo) => Promise<Memo>, after = () => {}) => void ([rescue, redraw] = [f, after]),
    /** 지웠던 메모를 되살렸다. 지울 때 저장하지 못한 글이 있으면 저장한다. */
    async revived(id: string) {
      const e = entries.get(id);
      if (e?.parked && e.want) await save(e.want.memo, e.want.blocks, e.want.md, e.want.typed).catch(() => {});
    },
    /** 지난번에 저장하지 못하고 꺼진 글. 다시 저장한다. 지운 메모의 것은 버린다. */
    restore(left: Record<string, Unsaved>) {
      return Promise.all(
        Object.entries(left).map(async ([id, u]) => {
          if (entries.has(id)) return;
          const p = save({ id, md: u.disk } as Memo, u.blocks, u.md);
          const e = entries.get(id)!;
          Object.assign(e, { maybe: u.maybe.includes(u.md) ? u.maybe : [u.md, ...u.maybe], held: true });
          await p.catch((err) => {
            if (!e.parked) return err === MOVED ? void Promise.reject(err) : undefined;
            e.want = undefined;
            note(id, e);
            entries.delete(id);
          });
        }),
      );
    },
    /** 앱을 끄기 전에: 하던 저장과 옆 파일 쓰기가 끝날 때까지 기다린다. */
    async settle() {
      await Promise.all([...entries.values()].map((e) => e.tail));
      await holding;
    },
  };
}
export const keeper = createKeeper({ send: api.save, hold: api.hold });
