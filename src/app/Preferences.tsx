import { useEffect, useState } from "react";
import { flushAll } from "./flush";
import { api, type Prefs, type UpdateStatus } from "../ipc";
import { hh } from "./Schedule";

export function useUpdates() {
  const [status, setStatus] = useState<UpdateStatus>();
  const [error, setError] = useState("");
  useEffect(() => {
    const off = api.on<UpdateStatus>("update_status", setStatus);
    off.then(() => api.update()).then(setStatus).catch((e) => setError(String(e)));
    return () => { void off.then((stop) => stop()); };
  }, []);
  async function check() {
    setError("");
    try {
      await api.update(true);
    } catch (e) {
      setError(String(e));
    }
  }
  return { status, check, error };
}

function UpdateControls({ updates }: { updates: ReturnType<typeof useUpdates> }) {
  const { status, check, error } = updates;
  const [confirm, setConfirm] = useState<string>();
  const [failure, setFailure] = useState("");
  const [installing, setInstalling] = useState(false);
  async function install() {
    if (!confirm || confirm !== status?.ready) return;
    setInstalling(true);
    try {
      if (!(await flushAll())) throw new Error("저장하지 못한 설정이 있어요.");
      await api.installUpdate(confirm);
    } catch (e) {
      setFailure(String(e));
      setInstalling(false);
      setConfirm(undefined);
    }
  }
  const message = failure || error || status?.message;
  return (
    <>
      <div className="row">
        <span>DeskBoard {status?.version}</span>
        <button disabled={status?.busy || installing}
          onClick={() => { setFailure(""); setConfirm(undefined); void check(); }}>
          {status?.busy ? "업데이트 확인 중…" : "지금 확인"}
        </button>
      </div>
      {message && <small role="status">{message}</small>}
      {status?.ready && (
        confirm === status.ready ? (
          <div className="confirm">
            메모 편집을 마쳤나요? DeskBoard를 종료하고 {status.ready} 설치 후 다시 열어요.
            <div className="row">
              <button disabled={installing} onClick={() => setConfirm(undefined)}>나중에</button>
              <button disabled={installing || status.busy} onClick={install}>설치하고 다시 시작</button>
            </div>
          </div>
        ) : (
          <button disabled={status.busy} onClick={() => setConfirm(status.ready ?? undefined)}>
            새 버전 {status.ready} 설치
          </button>
        )
      )}
    </>
  );
}

export function Preferences({ p, set, updates }: {
  p: Prefs;
  set: (v: Prefs) => void;
  updates: ReturnType<typeof useUpdates>;
}) {
  function change(patch: Partial<Prefs>) {
    api.prefs(patch).then(set);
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
        업데이트 자동 확인
        <input type="checkbox" checked={p.autoUpdate !== false}
          onChange={(e) => change({ autoUpdate: e.target.checked })} />
      </label>
      <small>오전 8시부터 오후 6시까지 2시간마다 GitHub에서 새 버전을 확인하고 받아 둡니다. 설치는 직접 선택합니다.</small>
      <UpdateControls updates={updates} />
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
