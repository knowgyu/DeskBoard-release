import { api } from "../ipc";
import type { Group } from "../model";
import { LOCKED, type Desk } from "./desk";

export type Groups = ReturnType<typeof groupActions>;
/** 묶음: 판의 groups(이름·색)와 메모의 group 값. */
export function groupActions(desk: Desk) {
  const { day, past, set, history, say, guard, writable, patch } = desk;
  const all = () => day!.groups ?? [];
  const membersOf = (gid: string) => day!.memos.filter((m) => m.group === gid);
  const join = (ids: string[], group: string | null) => patch(ids.map((id) => ({ id, group })));

  async function save(groups: Group[]) {
    await api.groups(groups);
    set((d) => d && { ...d, groups });
  }
  /** 고른 메모를 새 묶음으로 묶는다. 다른 묶음에서 빠져 비게 된 묶음은 없앤다. */
  async function group(ids: string[]) {
    ids = writable(ids);
    if (past || ids.length < 2) return;
    const before = all();
    const old = day!.memos.filter((m) => ids.includes(m.id)).map((m) => ({ id: m.id, group: m.group ?? null }));
    const id = "g_" + Date.now().toString(36) + Math.random().toString(36).slice(2, 8);
    const left = day!.memos.filter((m) => !ids.includes(m.id) && m.group).map((m) => m.group);
    const after = [...before.filter((g) => left.includes(g.id)), { id, title: "묶음", color: "blue" as const }];
    const apply = async () => {
      guard(ids);
      await save(after);
      await join(ids, id);
    };
    await apply();
    history.record(apply, async () => {
      await patch(old);
      await save(before);
    });
    say("묶었어요 · 이름표를 더블클릭하면 이름을 바꿀 수 있어요");
  }
  /** 묶음을 푼다(메모는 그대로). */
  async function ungroup(gid: string) {
    const before = all();
    const members = membersOf(gid).map((m) => m.id);
    if (writable(members).length !== members.length) return say(LOCKED);
    const apply = async () => {
      await join(members, null);
      await save(before.filter((g) => g.id !== gid));
    };
    await apply();
    history.record(apply, async () => {
      guard(members);
      await save(before);
      await join(members, gid);
    });
  }
  /** 메모 하나를 묶음에서 뺀다. 하나만 남으면 묶음 자체를 푼다. */
  async function leave(id: string) {
    const gid = day!.memos.find((x) => x.id === id)?.group;
    if (!gid) return;
    if (membersOf(gid).length < 3) return ungroup(gid);
    await join([id], null);
    history.record(() => join([id], null), () => join([id], gid));
  }
  const rename = (gid: string, title: string) => save(all().map((g) => (g.id === gid ? { ...g, title } : g)));
  function fold(gid: string) {
    const groups = all().map((g) => (g.id === gid ? { ...g, collapsed: !g.collapsed } : g));
    desk.select([]);
    desk.edit(undefined);
    // 지난 판은 보기만 바꾸고 저장하지 않는다.
    if (past) set({ ...day!, groups });
    else void save(groups);
  }
  return { group, ungroup, leave, rename, fold };
}
