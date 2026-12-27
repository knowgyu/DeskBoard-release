// 판 위쪽 안내: 앱이 꺼졌거나 PC가 자는 사이 놓친 알림(FR-39), 처음 며칠은 어제 메모가 간 곳(FR-22).
import { useEffect, useState } from "react";
import { Archive, BellRing, X } from "lucide-react";
import { api, type Notices as Data } from "../ipc";
import { alarmText, dayName } from "../dates";

export function Notices({
  today,
  alarms,
  go,
  open,
}: {
  today: string;
  /** 메모에 걸린 알림들. 알림을 다시 걸거나 메모를 지우면 바뀐다. */
  alarms: string;
  /** 오늘 판의 메모로 간다. */
  go: (memo: string) => void;
  /** 지난 판을 연다. */
  open: (day: string) => void;
}) {
  const [data, set] = useState<Data>();
  const [list, show] = useState(false);
  const run = (...a: Parameters<typeof api.notices>) => api.notices(...a).then(set, () => {});
  useEffect(() => {
    const off = api.on("notices_changed", () => void run());
    return () => void off.then((f) => f());
  }, []);
  useEffect(() => void run(), [alarms]);
  if (!data) return null;
  const { missed, moved } = data;
  if (missed.length) {
    const time = (m: Data["missed"][0]) => alarmText(new Date(m.at));
    const one = missed.length === 1 ? missed[0] : undefined;
    return (
      <div className="band-wrap notices">
        <div className="band ui-body" role="status">
          <BellRing className="spark" size={16} />
          <span className="what">{one ? `놓친 알림 · ${time(one)} ${one.text}` : `놓친 알림 ${missed.length}개`}</span>
          <button className="go" onClick={() => show(!list)}>
            {list ? "접기" : "보기"}
          </button>
          <button className="x" aria-label="놓친 알림 모두 확인" title="모두 확인" onClick={() => void run("seen")}>
            <X size={16} />
          </button>
        </div>
        {list && (
          <div className="band-list">
            <div className="hd ui-label">
              <BellRing className="spark-ink" size={16} />
              DeskBoard나 PC가 꺼져 있는 동안 울리지 못했어요
            </div>
            {missed.map((m) => (
              <div className="ln stale" key={m.id}>
                <p>
                  {m.memo ? (
                    <button className="link" onClick={() => go(m.memo!)}>
                      {m.text}
                    </button>
                  ) : (
                    <span className="link">{m.text}</span>
                  )}
                  <small>
                    {time(m)}
                    {m.day ? " 일정" : " 알림"}
                  </small>
                </p>
                <button className="ok" onClick={() => void run("later", m.id, m.day)}>
                  10분 뒤 다시
                </button>
                <button className="no" onClick={() => void run("seen", m.id)}>
                  확인
                </button>
              </div>
            ))}
          </div>
        )}
      </div>
    );
  }
  if (!moved) return null;
  const name = dayName(moved.day, today).split(" · ")[0];
  return (
    <div className="band-wrap notices">
      <div className="band ui-body" role="status" title="고정한 메모, 안 끝낸 할 일, 마지막에 쓴 메모는 오늘 보드에 남아요">
        <Archive className="spark" size={16} />
        <span className="what">
          {name} 메모 {moved.count}개는 지난 보드에 있어요
        </span>
        <button className="go" onClick={() => void run("moved").then(() => open(moved.day))}>
          보기
        </button>
        <button className="x" aria-label="안내 닫기" onClick={() => void run("moved")}>
          <X size={16} />
        </button>
      </div>
    </div>
  );
}
