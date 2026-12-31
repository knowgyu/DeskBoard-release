// AI on the board (FR-53~57): settings, the morning suggestion band, and the split panel.
// AI only proposes. Nothing changes until the user presses 받기, and every 받기 can be undone.
import type { History } from "../desk/undo";
import { useFlush } from "./flush";
import { rebase, useLive } from "./draft";
import { useEffect, useRef, useState } from "react";
import {
  CalendarClock,
  Combine,
  Group as GroupIcon,
  ListChecks,
  Pin,
  Sparkles,
  X,
} from "lucide-react";
import {
  api,
  type AiConfig,
  type AiKind,
  type Part,
  type Suggestions,
  type Tidy,
} from "../ipc";

export function useAi(today?: string) {
  const [cfg, setCfg] = useState<AiConfig>();
  const [tidy, setTidy] = useState<Suggestions>(null);
  const [opened, open] = useState(0);
  async function request() {
    const next = await api.suggestions(true);
    setTidy(next);
    open((n) => n + 1);
    if (next?.busy) await refresh();
  }
  const refresh = () => api.suggestions().then(setTidy, () => setTidy(null));
  useEffect(() => {
    open(0);
    void api.ai().then(setCfg);
    void refresh();
    const offs = [
      api.on("ai_changed", () => {
        void api.ai().then(setCfg);
        void refresh();
      }),
      api.on("suggestions", refresh),
    ];
    return () => offs.forEach((p) => p.then((off) => off()));
  }, [today]);
  return {
    cfg,
    ready: !!cfg?.ok && cfg.kind !== "off",
    tidy,
    request,
    opened,
    setTidy,
    refresh,
  };
}

// Korean particle by the last syllable's final consonant: 을/를, 으로/로.
export function josa(word: string, pair: "을를" | "으로") {
  const c = word.charCodeAt(word.length - 1);
  if (c < 0xac00 || c > 0xd7a3) return pair === "을를" ? "을(를)" : "(으)로";
  const tail = (c - 0xac00) % 28;
  if (pair === "을를") return tail ? "을" : "를";
  return tail && tail !== 8 ? "으로" : "로";
}
const quote = (s?: string) => "“" + (s || "메모") + "”";
const obj = (s?: string) => quote(s) + josa(s || "메모", "을를");
export function describe(t: Tidy) {
  const n = t.names ?? [];
  switch (t.action) {
    case "pin":
      return obj(n[0]) + " 고정 메모로 옮겨요";
    case "remove_checked":
      return quote(n[0]) + "에서 체크된 줄을 지워요";
    case "merge": {
      const name = t.title ?? n[0];
      return (
        "메모 " +
        t.ids.length +
        "개를 " +
        quote(name) +
        josa(name || "메모", "으로") +
        " 합쳐요"
      );
    }
    case "group": {
      const name = t.title ?? "묶음";
      return "메모 " + t.ids.length + "개를 " + quote(name) + " 묶음으로 모아요";
    }
    case "to_timetable":
      return (
        "오늘 " +
        t.start +
        "~" +
        t.end +
        " " +
        obj(t.title) +
        " 시간표에 넣어요"
      );
  }
}
const icons = {
  pin: Pin,
  remove_checked: ListChecks,
  merge: Combine,
  group: GroupIcon,
  to_timetable: CalendarClock,
};

export function Band({
  opened,
  request,
  data,
  setData,
  reload,
  history,
  glow,
  pack,
}: {
  opened: number;
  request: () => void;
  data: Suggestions;
  setData: (s: Suggestions) => void;
  reload: () => Promise<void>;
  history: History;
  glow: (ids: string[]) => void;
  /** 묶음 제안을 받으면 흩어진 메모를 한자리에 모은다(되돌리기는 받기와 함께). */
  pack?: (ids: string[]) => Promise<void>;
}) {
  const [open, show] = useState(false);
  const [busy, work] = useState(false);
  const [error, fail] = useState("");
  useEffect(() => {
    show(opened > 0);
    fail("");
  }, [opened]);
  if (!data || !data.ready || data.closed) return null;
  const items = data.items.map((t, i) => ({ t, i }));
  const waiting = items.filter((x) => x.t.status === "open");
  const count = data.sent ? <span className="ui-small">어제 메모 {data.sent}개를 AI에 보냈어요</span> : null;
  if (!waiting.length) {
    if (!data.busy && !data.failed && !open && !data.sent) return null;
    if (data.items.length && !open) return null;
    return (
      <div className="band-wrap">
        <div className="band ui-body" role="status">
          <Sparkles className="spark" size={16} />
          <span>{data.busy ? "어제 메모를 정리하고 있어요…" : data.failed ? "정리 제안을 만들지 못했어요" :
            data.sent === 0 ? "AI에 보낼 어제 메모가 없어요" : "남은 정리 제안이 없어요"}
          {count && <><br />{count}</>}</span>
          {data.failed && <button className="go" onClick={request}>다시 시도</button>}
          {!data.busy && <button className="x" aria-label="제안 닫기" onClick={async () => setData(await api.tidy("close"))}><X size={16} /></button>}
        </div>
      </div>
    );
  }
  async function accept(list: { t: Tidy; i: number }[]) {
    work(true);
    fail("");
    const done: number[] = [];
    try {
      for (const { i } of list) {
        setData(await api.tidy("apply", i));
        done.push(i);
      }
    } catch (e) {
      fail(String(e));
    }
    work(false);
    if (!done.length) return;
    await reload();
    for (const { t, i } of list) if (t.action === "group" && done.includes(i)) await pack?.(t.ids);
    glow(list.flatMap((x) => (done.includes(x.i) ? [x.t.ids[0]] : [])));
    history.push(async () => {
      for (const i of [...done].reverse()) setData(await api.tidy("undo", i));
      await reload();
    });
  }
  async function reject(i: number) {
    setData(await api.tidy("reject", i));
    history.push(async () => setData(await api.tidy("undo", i)));
  }
  return (
    <div className="band-wrap">
      <div className="band ui-body" role="status">
        <Sparkles className="spark" size={16} />
        <span>어제 메모 정리 제안이 {waiting.length}개 있어요{count && <><br />{count}</>}</span>
        <button className="go" onClick={() => show(!open)}>
          {open ? "접기" : "보기"}
        </button>
        <button
          className="x"
          aria-label="제안 닫기"
          onClick={async () => setData(await api.tidy("close"))}
        >
          <X size={16} />
        </button>
      </div>
      {open && (
        <div className="band-list">
          <div className="hd ui-label">
            <Sparkles className="spark-ink" size={16} />
            AI가 만든 제안이에요. 적용한 것만 보드에 반영돼요
            <span className="sp" />
            <button disabled={busy} onClick={() => accept(waiting)}>
              모두 적용
            </button>
          </div>
          {waiting.map(({ t, i }) => {
            const Icon = icons[t.action];
            return (
              <div className="ln" key={i}>
                <span className="kind">
                  <Icon size={16} />
                </span>
                <p>
                  {describe(t)}
                  <small>{t.reason}</small>
                </p>
                <button
                  className="ok"
                  disabled={busy}
                  onClick={() => accept([{ t, i }])}
                >
                  적용
                </button>
                <button
                  className="no"
                  disabled={busy}
                  onClick={() => reject(i)}
                >
                  거절
                </button>
              </div>
            );
          })}
          {error && <p className="err ui-small">{error}</p>}
        </div>
      )}
    </div>
  );
}

const kinds = {
  todo: "할 일",
  schedule: "일정",
  contact: "연락처",
  note: "참고",
};
export function SplitPanel({
  id,
  close,
  reload,
  history,
  glow,
}: {
  id: string;
  close: () => void;
  reload: () => Promise<void>;
  history: History;
  glow: (ids: string[]) => void;
}) {
  const [parts, setParts] = useState<Part[]>();
  const [error, fail] = useState("");
  const [busy, work] = useState(false);
  useEffect(() => {
    api.split(id).then(setParts, (e) => fail(String(e)));
  }, [id]);
  async function accept() {
    work(true);
    try {
      const ids = await api.splitApply(id, "apply");
      await reload();
      glow(ids);
      history.push(async () => {
        await api.splitApply(id, "undo");
        await reload();
      });
      close();
    } catch (e) {
      fail(String(e));
      work(false);
    }
  }
  return (
    <div className="band-wrap">
      <div className="band-list">
        <div className="hd ui-label">
          <Sparkles className="spark-ink" size={16} />
          {parts
            ? "메모 " + parts.length + "개로 나누는 제안이에요"
            : error
              ? "나누기 제안"
              : "AI가 나누는 중…"}
          <span className="sp" />
          {parts && (
            <button disabled={busy} onClick={accept}>
              적용
            </button>
          )}
          <button className="no" aria-label="닫기" onClick={close}>
            <X size={16} />
          </button>
        </div>
        {parts?.map((p, n) => (
          <div className="ln" key={n}>
            <span className="kind ui-small">{kinds[p.kind]}</span>
            <p>
              {p.title}
              {p.start && (
                <small>
                  {p.start}~{p.end} 시간표에도 넣어요
                </small>
              )}
              <small>
                {p.md
                  .split("\n")
                  .slice(2)
                  .map((l) => l.replace(/^\* \[ \] /, "").trim())
                  .filter(Boolean)
                  .join(" · ")
                  .slice(0, 90)}
              </small>
            </p>
          </div>
        ))}
        {parts && (
          <p className="ui-small note">
            원래 메모는 그대로 두고, 오른쪽에 새 메모를 만들어요.
          </p>
        )}
        {error && <p className="err ui-small">{error}</p>}
      </div>
    </div>
  );
}

const choices: [AiKind, string][] = [
  ["off", "끄기"],
  ["api", "API 연결 (사내 서버 등)"],
  ["codex", "Codex 앱"],
  ["claude", "Claude 앱"],
  ["gemini", "Gemini CLI"],
];
/** 접힌 칸의 저장이 거절되면 펼쳐서 이유가 보이게 한다. */
function reveal(el: Element | null) {
  el?.closest("details")?.setAttribute("open", "");
  return false;
}
// FR-64: 사내 토큰 접두사·서버 이름처럼 규칙이 모르는 비밀. 한 줄에 하나, 대소문자 무시.
function BlockWords() {
  /** lost: 저장된 글자를 읽지 못했다. 다시 정할 때까지 AI에 아무것도 보내지 않는다(#22). */
  const { state, live, put, line } = useLive<{ saved?: string; text: string; lost?: boolean }>({ text: "" });
  const [note, say] = useState("");
  const flush = useFlush();
  useEffect(() => {
    void api.prefs().then((p) => {
      const saved = (p.aiBlock ?? []).join("\n");
      put({ saved, text: saved, lost: p.aiBlockLost });
    });
  }, []);
  // 저장한 것으로 보이기 전에 실제로 저장됐는지 확인한다. 실패하면 false.
  const save = (empty = false) => line.run(() => write(empty));
  async function write(empty: boolean) {
    if (live.current.lost) {
      // 잠깐 잠겼던 것이면 그 사이 읽힌다. 원래 글자를 지우지 않고 새로 적은 것을 더한다.
      const p = await api.prefs().catch(() => undefined);
      if (p && !p.aiBlockLost) {
        const saved = (p.aiBlock ?? []).join("\n");
        put({ saved, lost: false, text: [saved, live.current.text.trim()].filter(Boolean).join("\n") });
      }
    }
    const { saved, text, lost } = live.current;
    if (saved === undefined) return true;
    const words = [...new Set(text.split("\n").map((w) => w.trim()).filter(Boolean))];
    if (words.some((w) => w.length < 2 || w.length > 60) || words.length > 50) {
      say("저장하지 않았어요. 한 줄에 2~60자, 50줄까지 넣을 수 있어요");
      return false;
    }
    // 읽지 못한 목록을 빈 목록으로 바꾸는 것은 단추로만 한다.
    if (lost ? !words.length && !empty : words.join("\n") === saved) return true;
    try {
      const next = await api.prefs({ aiBlock: words });
      const kept = (next.aiBlock ?? []).join("\n");
      // 저장하는 사이 더 친 글자는 덮지 않는다. 칸을 떠나거나 닫을 때 저장한다(#23).
      const same = live.current.text === text;
      put({ saved: kept, text: same ? kept : live.current.text, lost: next.aiBlockLost });
      say(!same ? "" : words.length ? "저장했어요. 이 글자가 든 메모는 AI에 보내지 않아요" : "저장했어요");
      return true;
    } catch (e) {
      say("저장하지 않았어요. " + String(e));
      return false;
    }
  }
  const box = useRef<HTMLLabelElement>(null);
  flush.current = async () => (await save()) || reveal(box.current);
  if (state.saved === undefined) return null;
  return (
    <>
    <label className="col" ref={box}>
      이 글자가 들어간 메모는 AI에 보내지 않기
      <textarea
        rows={3}
        spellCheck={false}
        placeholder={"한 줄에 하나씩 (예: 사내 토큰 앞부분, 서버 이름)"}
        value={state.text}
        onChange={(e) => put({ text: e.target.value })}
        onBlur={() => void save()}
      />
      {note && <small>{note}</small>}
    </label>
    {state.lost && (
      <div className="row">
        <small role="status">저장된 글자를 읽지 못해 지금은 AI에 아무것도 보내지 않아요. 글자를 다시 적어 주세요.</small>
        {!state.text.trim() && <button className="btn" onClick={() => void save(true)}>비워 두기</button>}
      </div>
    )}
    </>
  );
}

function ModelPicker({ cfg, draft, edit, save, disabled, keyEntered }: {
  cfg: AiConfig;
  draft: AiConfig;
  edit: (next: AiConfig) => void;
  save: (next: AiConfig) => void;
  disabled: boolean;
  keyEntered: boolean;
}) {
  const { kind, url } = cfg;
  const [ids, setIds] = useState<string[]>([]);
  const [message, setMessage] = useState("");
  const [loading, setLoading] = useState(false);
  const [refresh, setRefresh] = useState(0);
  const [manual, setManual] = useState(kind === "gemini");
  // Only ask once per connection. Selecting a model clears ok, but keeps this list.
  const [needsKey] = useState(kind === "api" && cfg.has_key && !cfg.ok && !keyEntered);
  const canLoad = kind !== "gemini" && (kind !== "api" || !!url);
  useEffect(() => {
    if (!canLoad || (!refresh && needsKey)) return;
    let active = true;
    setLoading(true);
    setMessage("");
    api.aiModels(kind, url, keyEntered || refresh > 0).then(
      (list) => {
        if (!active) return;
        setIds(list);
        if (!list.length) setMessage("사용할 수 있는 모델이 없어요");
      },
      (error) => { if (active) setMessage(String(error)); },
    ).finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [kind, url, canLoad, refresh, keyEntered, needsKey]);
  const selected = draft.model && !ids.includes(draft.model) ? [draft.model, ...ids] : ids;
  return (
    <>
      <div className="row">
        <label className="row model-picker">
          모델
          <select
            disabled={disabled}
            value={manual ? "manual" : "id:" + draft.model}
            onChange={(e) => {
              const value = e.target.value;
              setManual(value === "manual");
              if (value !== "manual") save({ ...draft, model: value.slice(3) });
            }}
          >
            <option value="id:" disabled={kind === "api"}>
              {kind === "api" ? (loading ? "불러오는 중…" : "모델 선택") : cfg.default_model ? "기본 · " + cfg.default_model : "기본 모델"}
            </option>
            {selected.map((id) => <option key={id} value={"id:" + id}>{id}</option>)}
            <option value="manual">직접 입력</option>
          </select>
        </label>
        {canLoad && (
          <button className="btn" disabled={disabled || loading} onClick={() => setRefresh(refresh + 1)}>
            {loading ? "불러오는 중…" : needsKey && !refresh ? "저장된 키로 불러오기" : "새로고침"}
          </button>
        )}
      </div>
      {message && <small role="status">{message}. 직접 입력할 수도 있어요.</small>}
      {manual && (
        <input
          aria-label="모델 이름"
          placeholder={cfg.default_model || "모델 이름"}
          disabled={disabled}
          value={draft.model}
          onChange={(e) => edit({ ...draft, model: e.target.value })}
          onBlur={() => draft.model !== cfg.model && save(draft)}
        />
      )}
    </>
  );
}

export function AiPrefs() {
  const { state, live, put, line } = useLive<{ cfg?: AiConfig; draft?: AiConfig; key: string }>({ key: "" });
  const { cfg, draft, key } = state;
  const setDraft = (next: AiConfig) => put({ draft: next });
  const [keyRevision, setKeyRevision] = useState(0);
  const [testing, test] = useState(false);
  const [result, setResult] = useState("");
  const [detail, setDetail] = useState<AiConfig["detail"]>();
  const flush = useFlush();
  useEffect(() => {
    void api.ai().then((c) => put({ cfg: c, draft: c }));
  }, []);
  // 주소·모델·예약 시각·키는 칸을 떠날 때 저장한다. 패널을 바로 닫아도 여기서 저장한다.
  const box = useRef<HTMLDetailsElement>(null);
  const pending = async () => {
    // 하던 저장이 끝난 뒤의 값으로 남은 것을 따진다(#23).
    await line.idle();
    const { cfg, draft, key } = live.current;
    return !cfg || !draft
      ? true
      : key ||
          draft.url !== cfg.url ||
          draft.model !== cfg.model ||
          (draft.tidyMinute ?? 480) !== (cfg.tidyMinute ?? 480)
        ? save(draft, key || undefined)
        : true;
  };
  flush.current = async () => (await pending()) || reveal(box.current);
  if (!cfg || !draft) return null;
  function save(next: AiConfig, k?: string) {
    const before = live.current.draft!;
    setResult("");
    setDraft(next);
    return line.run(async () => {
      try {
        const c = await api.ai(next, k);
        const now = live.current;
        if (k !== undefined || c.url !== now.cfg?.url) setKeyRevision((rev) => (k ? rev + 1 : 0));
        put({ cfg: c, draft: rebase(now.draft!, next, c), key: now.key === k ? "" : now.key });
        return true;
      } catch (e) {
        setDraft(rebase(live.current.draft!, next, before));
        setResult(String(e));
        return false;
      }
    });
  }
  async function check() {
    test(true);
    setResult("");
    setDetail(undefined);
    await line.idle();
    const c = await api.aiTest().catch((e) => ({ ...live.current.cfg!, error: String(e) }));
    test(false);
    put({ cfg: c, draft: c });
    setDetail(c.error ? c.detail : undefined);
    setResult(
      c.error
        ? c.error
        : "연결됐어요 (" + ((c.ms ?? 0) / 1000).toFixed(1) + "초)",
    );
  }
  const minute = draft.tidyMinute ?? 480;

  return (
    <details ref={box}>
      <summary className="row">
        <span>
          <span className="name">AI 연결</span>
          <small className={cfg.kind !== "off" && cfg.ok ? "on" : ""}>
            {cfg.kind === "off"
              ? "사용 안 함"
              : choices.find(([k]) => k === cfg.kind)?.[1] + (cfg.ok ? " · 연결됨" : " · 연결 확인 전")}
          </small>
        </span>
      </summary>
      <div className="fields">
      <label className="row">
        연결 방식
        <select
          disabled={testing}
          value={draft.kind}
          onChange={(e) =>
            save({ ...draft, kind: e.target.value as AiKind, model: "" })
          }
        >
          {choices.map(([k, label]) => (
            <option key={k} value={k}>
              {label}
              {k !== "off" && k !== "api" && cfg.found && !cfg.found[k]
                ? " · 찾을 수 없음"
                : ""}
            </option>
          ))}
        </select>
      </label>
      {draft.kind === "api" && (
        <>
          <label className="row">
            주소
            <input
              placeholder="http://10.0.0.5:8000/v1"
              disabled={testing}
              value={draft.url}
              onChange={(e) => setDraft({ ...draft, url: e.target.value })}
              onBlur={() => draft.url !== cfg.url && save(draft)}
            />
          </label>
          <label className="row">
            키
            <input
              type="password"
              autoComplete="off"
              placeholder={
                cfg.has_key ? "저장됨 · 바꾸려면 입력" : "없으면 비워 두기"
              }
              disabled={testing}
              value={key}
              onChange={(e) => put({ key: e.target.value })}
              onBlur={() => key && save(draft, key)}
            />
          </label>
          {cfg.has_key && (
            <button className="btn" disabled={testing} onClick={() => save(draft, "")}>키 삭제</button>
          )}
        </>
      )}
      {draft.kind !== "off" && (
        <ModelPicker
          key={JSON.stringify([cfg.kind, cfg.url, cfg.has_key, keyRevision])}
          cfg={cfg}
          draft={draft}
          edit={setDraft}
          save={save}
          disabled={testing || draft.kind !== cfg.kind || draft.url !== cfg.url || !!key}
          keyEntered={keyRevision > 0}
        />
      )}
      <small>{cfg.where}</small>
      {draft.kind !== "off" && (
        <>
          <div className="row">
            {cfg.ok
              ? "연결 확인됨"
              : "연결 확인 전이에요"}
            <button className="btn" disabled={testing} onClick={check}>
              {testing ? "확인 중…" : "연결 확인"}
            </button>
          </div>
          <label className="row">
            아침 정리 자동 실행
            <input type="checkbox" disabled={testing} checked={minute >= 0}
              onChange={(e) => save({ ...draft, tidyMinute: e.target.checked ? 480 : -1 })} />
          </label>
          {minute >= 0 && (
            <label className="row">
              아침 정리 제안 시각
              <input type="time" disabled={testing}
                value={String(Math.floor(minute / 60)).padStart(2, "0") + ":" + String(minute % 60).padStart(2, "0")}
                onChange={(e) => {
                  if (!e.target.value) return;
                  const [h, m] = e.target.value.split(":").map(Number);
                  setDraft({ ...draft, tidyMinute: h * 60 + m });
                }}
                onBlur={() => minute !== cfg.tidyMinute && save(draft)} />
            </label>
          )}
          <small>{minute >= 0 ? "예약 시각이나 그 뒤 처음 켤 때 하루 한 번 요청해요. 실패해도 자동으로 다시 보내지 않아요." : "보드 위의 반짝이 버튼을 누를 때만 정리해요."}</small>
          <small>아침 정리는 어제 보드의 글(고정·꺼낸 메모는 참고용), 나누기는 선택한 글만 보내요. 이미지·AI 제외·편집 잠금 메모는 빼요.</small>
          <small>자동 감지는 민감한 정보를 놓칠 수 있어요. 중요한 메모는 직접 AI에서 제외해 주세요.</small>
          <BlockWords />
        </>
      )}
      {result && <small role="status">{result}</small>}
      {(draft.kind === "claude" || draft.kind === "codex") && !cfg.ok && /로그인/.test(result) && (
        <div className="row">
          <small>열리는 창에서 로그인한 뒤 다시 "연결 확인"을 눌러 주세요</small>
          <button className="btn" onClick={() => api.aiLogin().catch((e) => setResult(String(e)))}>로그인 창 열기</button>
          {/* Claude Code 로그인이 없을 때: Codex는 데스크톱 앱 로그인을 그대로 쓰므로 바로 바꿔 볼 수 있다. */}
          {draft.kind === "claude" && cfg.found?.codex && (
            <button
              className="btn"
              onClick={async () => {
                await save({ ...draft, kind: "codex", model: "" });
                await check();
              }}
            >
              Codex 앱으로 바꾸기
            </button>
          )}
        </div>
      )}
      {detail && (detail.exe || detail.said) && (
        // 회사 PC처럼 여기서 확인할 수 없는 환경에서 원인을 알 수 있게, 실행한 파일과 그 답을 보인다.
        <details className="ai-detail ui-small">
          <summary>자세히</summary>
          {detail.exe && <code>{detail.exe}</code>}
          {detail.said && <p>{detail.said}</p>}
        </details>
      )}
      </div>
    </details>
  );
}
