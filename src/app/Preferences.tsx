import { api, type Prefs } from "../ipc";
import { hh } from "./Schedule";
export function Preferences({ p, set }: { p: Prefs; set: (v: Prefs) => void }) {
  function change(patch: Partial<Prefs>) {
    api.prefs({ ...p, ...patch }).then(set);
  }
  return (
    <>
      <label className="row">
        로그인 때 자동 실행
        <input
          type="checkbox"
          checked={p.startup}
          onChange={(e) => change({ startup: e.target.checked })}
        />
      </label>
      <label className="row">
        하루 경계 시각
        <input
          type="time"
          value={hh(p.boundary)}
          onChange={(e) => {
            if (e.target.value)
              change({ boundary: e.target.valueAsNumber / 60000 });
          }}
        />
      </label>
      <label className="row">
        자리 비움
        <select
          value={p.idle}
          onChange={(e) => change({ idle: +e.target.value })}
        >
          {[0, 1, 5, 10, 15, 30, 60].map((n) => (
            <option key={n} value={n}>
              {n ? n + "분" : "끄기"}
            </option>
          ))}
        </select>
      </label>
      <div className="row">
        시간표
        {(["start", "end"] as const).map((k) => (
          <select
            key={k}
            aria-label={k === "start" ? "시작" : "끝"}
            value={p[k]}
            onChange={(e) => change({ [k]: +e.target.value })}
          >
            {Array.from({ length: 25 }, (_, i) => i)
              .filter((n) => (k === "start" ? n < p.end : n > p.start))
              .map((n) => (
                <option key={n} value={n}>
                  {hh(n * 60)}
                </option>
              ))}
          </select>
        ))}
      </div>
      <label className="row">
        빈 곳 끌기
        <select
          value={p.drag}
          onChange={(e) => change({ drag: e.target.value as Prefs["drag"] })}
        >
          <option value="pan">판 이동 (Ctrl+끌기: 상자 선택)</option>
          <option value="select">상자 선택 (Space: 판 이동)</option>
        </select>
      </label>
      <label className="row">
        글에 날짜·시각·목록이 있으면 알림·시간표·체크리스트 제안
        <input
          type="checkbox"
          checked={p.hints !== false}
          onChange={(e) => change({ hints: e.target.checked })}
        />
      </label>
      <label className="row">
        아침에 오래 남은 할 일과 지난주 돌아보기 보여 주기
        <input
          type="checkbox"
          checked={p.morning !== false}
          onChange={(e) => change({ morning: e.target.checked })}
        />
      </label>
      <label className="row">
        테마
        <select
          value={p.theme}
          onChange={(e) => change({ theme: e.target.value })}
        >
          <option value="system">Windows 따라가기</option>
          <option value="light">라이트</option>
          <option value="dark">다크</option>
        </select>
      </label>
      <button onClick={() => api.folder().then(set)}>데이터 폴더 바꾸기</button>
      <small>{p.root}</small>
    </>
  );
}
