import { useState } from "react";
import type { Calendar, Hit } from "../ipc";
import { ChevronLeft, ChevronRight, CalendarDays, ChevronUp, ChevronDown } from "lucide-react";
import { Resizer, useWidth } from "./Resizer";
import type { Day } from "../model";
import { dayName, dayText } from "../dates";
export function Archive({
  data,
  day,
  visit,
  go,
  open,
  toggle,
  hits,
}: {
  data: Calendar;
  day: Day;
  /** 날을 골라 열 때마다 바뀐다. */
  visit: number;
  go: (date?: string, id?: string) => void;
  open: boolean;
  toggle: () => void;
  hits?: Hit[];
}) {
  // 달력에서 둘러보는 달. 어디서든 날을 골라 열면 그 판의 달로 돌아온다.
  const [browsed, browse] = useState({ visit, by: 0 });
  const offset = browsed.visit === visit ? browsed.by : 0;
  const move = (by: number) => browse({ visit, by });
  // 지난 보드 목록은 평소에 접어 둔다. 펼친 것은 다음에 켤 때도 남는다.
  const [listed, list] = useState(() => localStorage.getItem("open:past") === "1");
  const showList = () => {
    localStorage.setItem("open:past", listed ? "0" : "1");
    list(!listed);
  };
  const width = useWidth("archive", 232, 232, 420);
  const d = new Date(day.day + "T12:00");
  const first = new Date(d.getFullYear(), d.getMonth() + offset, 1);
  const end = new Date(first.getFullYear(), first.getMonth() + 1, 0).getDate();
  const prefix =
    first.getFullYear() +
    "-" +
    String(first.getMonth() + 1).padStart(2, "0") +
    "-";
  const dates = new Map(data.days.map((e) => [e.day, e]));
  return (
    <aside
      className={"panel archive ui-small " + (open ? "" : "mini")}
      style={open ? { width: width.width } : undefined}
    >
      {open && <Resizer side="right" width={width} />}
      {open ? (
        <div className="row">
          <CalendarDays className="lead" />
          <b className="ui-title">{first.getMonth() + 1}월</b>
          {first.getFullYear()}
          <button aria-label="이전 달" onClick={() => move(offset - 1)}>
            <ChevronLeft />
          </button>
          <button aria-label="다음 달" onClick={() => move(offset + 1)}>
            <ChevronRight />
          </button>
          <button className="fold" aria-label="달력 접기" title="접기" onClick={toggle}>
            <ChevronUp />
          </button>
        </div>
      ) : (
        // 접으면 머리줄만 남는다.
        <button className="folded" aria-label="달력 펼치기" onClick={toggle}>
          <CalendarDays />
          <span>
            {d.getMonth() + 1}월 {d.getDate()}일 ({"일월화수목금토"[d.getDay()]})
          </span>
          <ChevronDown />
        </button>
      )}
      {open && (
        <>
          <div className="month">
            {[..."일월화수목금토"].map((x) => (
              <span key={x}>{x}</span>
            ))}
            {Array.from({ length: first.getDay() }, (_, i) => (
              <i key={"d" + i} />
            ))}
            {Array.from({ length: end }, (_, i) => {
              const date = prefix + String(i + 1).padStart(2, "0");
              const e = dates.get(date);
              const n = e?.count ?? 0;
              return (
                <button
                  key={date}
                  disabled={!e}
                  title={e && [dayText(date), counts(e), ...(e.titles ?? [])].join("\n")}
                  data-today={date === day.today}
                  aria-pressed={date === day.day}
                  data-notes={n > 0}
                  style={
                    {
                      "--density": Math.min(6, Math.ceil(n / 4)),
                    } as React.CSSProperties
                  }
                  onClick={() => go(date)}
                >
                  {i + 1}
                </button>
              );
            })}
          </div>
          {!hits && (
            <button className="folded past-list" aria-expanded={listed} onClick={showList}>
              <span className="ui-label">지난 보드</span>
              {listed ? <ChevronUp /> : <ChevronDown />}
            </button>
          )}
          <div className="results">
            {hits ? (
              hits.map((h) => (
                <button key={h.day + h.id} onClick={() => go(h.day, h.id)}>
                  <b title={dayText(h.day)}>{dayName(h.day, day.today)}</b>
                  <Excerpt hit={h} />
                </button>
              ))
            ) : listed && (
              <>
                {data.days
                  .filter((e) => e.day < day.today)
                  .map((e) => (
                    <button key={e.day} className="past" title={dayText(e.day)} onClick={() => go(e.day)}>
                      <span className="chip">{+e.day.slice(8)}</span>
                      <span className="what">
                        <b>
                          {dayName(e.day, day.today)}
                          <small>{counts(e)}</small>
                        </b>
                        {e.titles?.map((t, i) => (
                          <span key={i} className="title">
                            {t}
                          </span>
                        ))}
                      </span>
                    </button>
                  ))}
              </>
            )}
          </div>
        </>
      )}
    </aside>
  );
}

const counts = (e: Calendar["days"][number]) => "메모 " + e.count + (e.slots ? " · 일정 " + e.slots : "");

/** 찾은 자리 앞뒤 한 줄. 찾은 말은 강조한다(글자 단위 위치라 한글도 그대로 자른다). */
function Excerpt({ hit }: { hit: Hit }) {
  const c = [...hit.text];
  const [a, b] = hit.at ?? [0, 0];
  return (
    <span className="excerpt">
      {c.slice(0, a).join("")}
      {b > a && <mark>{c.slice(a, b).join("")}</mark>}
      {c.slice(b).join("")}
    </span>
  );
}
