// FR-71·FR-72 아침 확인: 오래 남은 할 일과 지난주 돌아보기. 앱이 직접 센다(AI 없음).
// AI 요약은 사용자가 누를 때만 붙고, 메모로 남기는 것도 사용자가 고를 때만이다.
import { useEffect, useState } from "react";
import { CalendarCheck, Clock, Sparkles, X } from "lucide-react";
import { api, type Morning as Data } from "../ipc";

const week = "일월화수목금토";
export function dayLabel(d: string) {
  const t = new Date(d + "T12:00:00Z");
  return `${t.getUTCMonth() + 1}/${t.getUTCDate()}(${week[t.getUTCDay()]})`;
}
const short = (d: string) => {
  const [, m, day] = d.split("-");
  return `${+m}/${+day}`;
};
const min = (t: string) => +t.slice(0, 2) * 60 + +t.slice(3, 5);
const hhmm = (n: number) => `${String(Math.floor(n / 60)).padStart(2, "0")}:${String(n % 60).padStart(2, "0")}`;
/** 시간표에서 from(분)부터 to(분)까지 30분 단위로 길이 len이 비어 있는 첫 시각. */
export function freeSlot(rows: { start: string; end: string }[], from: number, to: number, len = 60) {
  for (let t = Math.ceil(from / 30) * 30; t + len <= to; t += 30) {
    if (!rows.some((r) => min(r.start) < t + len && t < min(r.end))) return { start: hhmm(t), end: hhmm(t + len) };
  }
}

/** 지난주 돌아보기 메모 본문. 체크박스가 아닌 목록이라 할 일 기록에 다시 잡히지 않는다. */
export function weekNote(w: NonNullable<Data["week"]>, summary?: string) {
  const out = [`### 지난주 돌아보기 (${short(w.from)}–${short(w.to)})`, ""];
  if (summary) out.push(summary, "");
  const list = (title: string, rows: string[]) => {
    if (!rows.length) return;
    out.push(`**${title}**`, ...rows.map((r) => "- " + r), "");
  };
  list("끝낸 일", w.done.map((t) => t.text));
  list("일정", w.slots.map((s) => `${dayLabel(s.day)} ${s.start} ${s.title}`));
  list("남은 일", w.left.map((t) => t.text));
  return out.join("\n").trimEnd() + "\n";
}

const MAX = 5;
function Rows({ title, rows }: { title: string; rows: string[] }) {
  if (!rows.length) return null;
  return (
    <div className="wk">
      <b className="ui-label">
        {title} {rows.length}
      </b>
      <ul>
        {rows.slice(0, MAX).map((r, i) => (
          <li key={i}>{r}</li>
        ))}
        {rows.length > MAX && <li className="more">외 {rows.length - MAX}개</li>}
      </ul>
    </div>
  );
}

export function Morning({
  today,
  aiReady,
  go,
  split,
  schedule,
  note,
}: {
  today: string;
  aiReady: boolean;
  go: (memo: string) => void;
  /** 할 일 아래에 빈 하위 할 일 둘을 넣고 그 메모를 편집한다. */
  split: (memo: string, block: string) => Promise<boolean>;
  /** 시간표의 다음 빈 시간에 넣는다. */
  schedule: (memo: string, text: string) => Promise<void>;
  note: (md: string) => Promise<void>;
}) {
  const [data, setData] = useState<Data>();
  const [open, show] = useState(false);
  const [summary, setSummary] = useState<string>();
  const [busy, work] = useState(false);
  const [msg, say] = useState("");
  useEffect(() => {
    api.morning().then(setData, () => setData(undefined));
    setSummary(undefined);
    say("");
  }, [today]);
  if (!data || (!data.stale.length && !data.week)) return null;
  const run = async (f: () => Promise<unknown>) => {
    work(true);
    say("");
    try {
      await f();
    } catch (e) {
      say(String(e));
    }
    work(false);
  };
  const refresh = async (op?: "quiet" | "close" | "week", id?: string) => setData(await api.morning(op, id));
  const w = data.week;
  const parts = [
    data.stale.length ? `오래 남은 할 일 ${data.stale.length}개` : "",
    w ? "지난주 돌아보기" : "",
  ].filter(Boolean);
  return (
    <div className="band-wrap morning">
      <div className="band ui-body" role="status">
        <CalendarCheck className="spark" size={16} />
        {parts.join(" · ")}
        <button className="go" onClick={() => show(!open)}>
          {open ? "접기" : "보기"}
        </button>
        <button className="x" aria-label="아침 확인 닫기" onClick={() => run(() => refresh("close"))}>
          <X size={16} />
        </button>
      </div>
      {open && (
        <div className="band-list">
          {data.stale.length > 0 && (
            <>
              <div className="hd ui-label">
                <Clock className="spark-ink" size={16} />
                판이 있던 날로 3일 넘게 남은 할 일이에요
              </div>
              {data.stale.map((t) => (
                <div className="ln stale" key={t.id}>
                  <p>
                    <button className="link" onClick={() => go(t.memo)}>
                      “{t.text}”
                    </button>
                    <small>{t.days}일째 남아 있어요</small>
                  </p>
                  <button
                    className="ok"
                    disabled={busy || t.editLock}
                    title={t.editLock ? "편집 잠금을 먼저 풀어 주세요" : "하위 할 일로 쪼개요"}
                    onClick={() => run(async () => (await split(t.memo, t.id)) && show(false))}
                  >
                    쪼개기
                  </button>
                  <button
                    className="ok"
                    disabled={busy}
                    onClick={() => run(() => schedule(t.memo, t.text))}
                  >
                    일정 잡기
                  </button>
                  <button className="no" disabled={busy} title="일주일 동안 묻지 않아요" onClick={() => run(() => refresh("quiet", t.id))}>
                    그대로 두기
                  </button>
                </div>
              ))}
            </>
          )}
          {w && (
            <div className="week">
              <div className="hd ui-label">
                <CalendarCheck className="spark-ink" size={16} />
                지난주 돌아보기 · {dayLabel(w.from)}–{dayLabel(w.to)}
                <span className="sp" />
                <button className="no" aria-label="지난주 돌아보기 닫기" disabled={busy} onClick={() => run(() => refresh("week"))}>
                  <X size={14} />
                </button>
              </div>
              {summary && (
                <p className="summary ui-body">
                  <Sparkles size={14} className="spark-ink" /> {summary}
                </p>
              )}
              <Rows title="끝낸 일" rows={w.done.map((t) => t.text)} />
              <Rows title="일정" rows={w.slots.map((s) => `${dayLabel(s.day)} ${s.start} ${s.title}`)} />
              <Rows title="남은 일" rows={w.left.map((t) => t.text)} />
              {!w.done.length && !w.slots.length && !w.left.length && (
                <p className="ui-small muted">지난주에 체크한 할 일이나 시간표 일정이 없어요.</p>
              )}
              <div className="acts">
                {aiReady && !summary && (w.done.length > 0 || w.slots.length > 0 || w.left.length > 0) && (
                  <button disabled={busy} onClick={() => run(async () => setSummary(await api.week()))}>
                    <Sparkles size={14} /> {busy ? "요약하는 중…" : "AI 요약 붙이기"}
                  </button>
                )}
                <button
                  className="ok"
                  disabled={busy}
                  onClick={() =>
                    run(async () => {
                      await note(weekNote(w, summary));
                      await refresh("week");
                    })
                  }
                >
                  메모로 남기기
                </button>
              </div>
            </div>
          )}
          {msg && <p className="err ui-small">{msg}</p>}
        </div>
      )}
    </div>
  );
}
