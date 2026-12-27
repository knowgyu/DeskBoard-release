import { useEffect, useRef, useState } from "react";
import { Search, Sparkles, X } from "lucide-react";
import { centered } from "../board/view";
import type { Desk } from "../desk/desk";
import { api, type Answer, type Hit } from "../ipc";

export type Finder = ReturnType<typeof useFind>;
/** 찾기: 이 판의 글은 바로, 슬라이드 속 글과 다른 날은 색인에서 이어 찾는다. */
export function useFind(desk: Desk, showArchive: () => void) {
  const { day, past } = desk;
  const [all, setAll] = useState(false);
  const [query, setQuery] = useState("");
  /** of: 어느 검색의 결과인지. 새 답이 오기 전에는 앞 검색의 결과가 그대로 보인다. */
  const [{ hits, of }, found] = useState<{ hits: Hit[]; of?: string }>({ hits: [] });
  const asked = JSON.stringify([all, query]);
  /** 오늘 판에 없을 때 알려 줄, 다른 날에서 찾은 메모 수. */
  const [elsewhere, others] = useState(0);
  const [preparing, prepare] = useState(false);
  /** FR-69: 모든 날 찾기에서 "AI에게 묻기"를 눌렀을 때의 답. 검색어가 바뀌면 지운다. */
  const [answer, reply] = useState<Answer & { q: string; busy?: boolean }>();
  // 720px 이하에서는 찾기 칸이 머리줄에 들어가지 않는다. 돋보기나 단축키로 머리줄 아래에 펼친다(#6).
  const [spread, setSpread] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const before = useRef<Element | null>(null);
  /** Enter로 다음에 갈 결과. 다른 날로 가도 이어서 센다. */
  const cursor = useRef({ of: "", n: 0 });

  function spreadOut() {
    if (!spread) before.current = document.activeElement;
    setSpread(true);
    // 펼친 칸이 그려진 뒤에 포커스를 줄 수 있다.
    requestAnimationFrame(() => {
      input.current?.focus();
      input.current?.select();
    });
  }
  function foldUp() {
    if (!spread) return;
    setSpread(false);
    const b = before.current as HTMLElement | null;
    before.current = null;
    if (b?.isConnected && b !== document.body) b.focus();
    else (document.activeElement as HTMLElement | null)?.blur();
  }
  /** Ctrl+F, Ctrl+Shift+F(모든 날). 지난 판에서 오늘 판 찾기를 열면 오늘로 돌아간다. */
  function open(everyDay: boolean) {
    setAll(everyDay);
    if (everyDay) showArchive();
    else if (past) void desk.go();
    spreadOut();
  }
  /** Esc. */
  function leave() {
    setQuery("");
    setAll(false);
    foldUp();
    if (document.activeElement === input.current) input.current?.blur();
  }
  async function ask() {
    const q = query.trim();
    reply({ q, answer: null, busy: true });
    const a = await api.ask(q).catch((e) => ({ answer: null, reason: String(e) }) as Answer);
    reply((v) => (v?.q === q ? { ...a, q } : v));
  }
  /** Enter: 찾은 메모를 차례로 보여 준다. */
  function next() {
    // 앞 검색의 메모로 데려가지 않는다(#15).
    if (of !== asked || !hits.length) return;
    const h = hits[cursor.current.n++ % hits.length];
    if (h.day !== day!.day) return void desk.go(h.day, h.id);
    const m = day!.memos.find((m) => m.id === h.id);
    if (!m) return;
    const d = { ...day! };
    desk.reveal(d, m);
    desk.set(d);
    desk.view(centered(m));
    desk.select([m.id]);
    desk.raise({ id: m.id });
  }
  useEffect(() => {
    const results = (hits: Hit[]) => found({ hits, of: asked });
    if (cursor.current.of !== asked) cursor.current = { of: asked, n: 0 };
    others(0);
    if (!query || !day) {
      results([]);
      return;
    }
    const here: Hit[] = all
      ? []
      : day.memos
          .filter((m) => m.md?.toLowerCase().includes(query.toLowerCase()))
          .map((m) => ({ day: day.day, id: m.id, text: m.md }));
    if (!all) results(here);
    let live = true;
    // Q45: 색인을 다시 만들 때만 오래 걸린다. 0.3초 넘게 기다리면 "검색 준비 중…"을 보인다.
    const slow = setTimeout(() => live && !here.length && prepare(true), 300);
    api
      .search(query)
      .then((r) => {
        if (!live) return;
        if (all) return results(r);
        const ids = new Set(day.memos.map((m) => m.id));
        const shown = new Set(here.map((h) => h.id));
        results([...here, ...r.filter((h) => h.day === day.day && ids.has(h.id) && !shown.has(h.id))]);
        others(new Set(r.filter((h) => !ids.has(h.id)).map((h) => h.id)).size);
      })
      .catch(() => {
        if (!live) return;
        if (all) results([]);
        desk.say("다른 날의 메모를 찾지 못했어요");
      })
      .finally(() => {
        clearTimeout(slow);
        if (live) prepare(false);
      });
    return () => {
      live = false;
      clearTimeout(slow);
      prepare(false);
    };
  }, [query, all, day?.memos]);
  return {
    all, query, setQuery, hits, elsewhere, preparing, spread, input,
    open, leave, spreadOut, foldUp, ask, next,
    answer: answer && all && answer.q === query.trim() ? answer : undefined,
    closeAnswer: () => reply(undefined),
  };
}

export function FindBox({ find, aiReady }: { find: Finder; aiReady: boolean }) {
  const { all, query, hits, elsewhere } = find;
  const count = hits.length ? (
    hits.length + "개"
  ) : elsewhere ? (
    <button title="모든 날에서 찾은 메모 보기" onMouseDown={(e) => e.preventDefault()} onClick={() => find.open(true)}>
      다른 날 {elsewhere}개
    </button>
  ) : (
    "없음"
  );
  return (
    <>
      <button className="search-toggle" aria-label="찾기 (Ctrl+F)" aria-expanded={find.spread} onClick={() => (find.spread ? find.foldUp() : find.spreadOut())}>
        <Search />
      </button>
      <label className={"search ui-body" + (find.spread ? " open" : "")}>
        <Search />
        <input
          ref={find.input}
          onBlur={() => !query && find.foldUp()}
          placeholder={all ? "모든 날에서 찾기" : "오늘 보드에서 찾기"}
          value={query}
          onChange={(e) => find.setQuery(e.target.value)}
          aria-busy={find.preparing}
          onKeyDown={(e) => e.key === "Enter" && find.next()}
        />
        {all && aiReady && query.trim().length >= 2 && (
          <button className="ask" title="AI에게 묻기 (지난 메모에서 답 찾기)" aria-label="AI에게 묻기" onClick={() => void find.ask()}>
            <Sparkles size={14} />
          </button>
        )}
        {find.preparing ? (
          <span className="preparing ui-label">검색 준비 중…</span>
        ) : (
          query && !all && <span className="preparing ui-label">{count}</span>
        )}
      </label>
    </>
  );
}

export function AnswerCard({ find, go }: { find: Finder; go: (day: string, id: string) => void }) {
  const { answer } = find;
  if (!answer) return null;
  return (
    <div className="answer ui-body" role="status">
      <Sparkles size={16} className="spark" />
      <div>
        {answer.busy ? (
          <p className="muted">지난 메모에서 찾는 중…</p>
        ) : answer.answer ? (
          <>
            <p>{answer.answer}</p>
            <div className="sources">
              {answer.sources?.map((s) => (
                <button key={s.id + s.day} onClick={() => go(s.day, s.id)}>
                  {s.title} <small>{s.day.slice(5).replace("-", "/")}</small>
                </button>
              ))}
            </div>
          </>
        ) : (
          <p className="muted">{answer.reason ?? "메모에서 답을 찾지 못했어요"}</p>
        )}
      </div>
      <button className="x" aria-label="닫기" onClick={find.closeAnswer}>
        <X size={14} />
      </button>
    </div>
  );
}
