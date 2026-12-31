import { useEffect, useState, type ReactNode } from "react";
import { flushAll } from "./flush";
import { api, type Prefs, type UpdateStatus } from "../ipc";
import { dayName } from "../dates";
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
        <span>
          <span className="name">업데이트</span>
          <small role="status">
            {status?.version} {message && "· " + message}
          </small>
        </span>
        <button className="btn" disabled={status?.busy || installing}
          onClick={() => { setFailure(""); setConfirm(undefined); void check(); }}>
          {status?.busy ? "확인 중…" : "지금 확인"}
        </button>
      </div>
      {status?.ready && (
        confirm === status.ready ? (
          <div className="confirm">
            메모 편집을 마쳤나요? DeskBoard를 종료하고 {status.ready} 설치 후 다시 열어요.
            <div className="row">
              <button className="btn" disabled={installing} onClick={() => setConfirm(undefined)}>나중에</button>
              <button className="primary" disabled={installing || status.busy} onClick={install}>설치하고 다시 시작</button>
            </div>
          </div>
        ) : (
          <div className="row">
            <span className="name">새 버전 {status.ready}</span>
            <button className="primary" disabled={status.busy} onClick={() => setConfirm(status.ready ?? undefined)}>
              설치
            </button>
          </div>
        )
      )}
    </>
  );
}

/** 제목과 한 줄 설명, 오른쪽에 조작 하나. label이라 글자를 눌러도 바뀐다. */
function Item({ name, hint, children }: { name: string; hint?: string; children: ReactNode }) {
  return (
    <label className="row">
      <span>
        <span className="name">{name}</span>
        {hint && <small>{hint}</small>}
      </span>
      {children}
    </label>
  );
}

function Choice<T extends string>({ name, hint, value, options, pick }: {
  name: string;
  hint?: string;
  value: T;
  options: [T, string][];
  pick: (v: T) => void;
}) {
  return (
    <div className="row" role="group" aria-label={name}>
      <span>
        <span className="name">{name}</span>
        {hint && <small>{hint}</small>}
      </span>
      <div className="seg">
        {options.map(([k, text]) => (
          <button key={k} aria-pressed={value === k} onClick={() => pick(k)}>
            {text}
          </button>
        ))}
      </div>
    </div>
  );
}

/** 저장 위치와 백업. 드물게 쓰므로 한 줄로 접어 두고, 접힌 채로도 상태는 보인다. */
function Storage({ p, set, backups, today, restore }: {
  p: Prefs;
  set: (v: Prefs) => void;
  backups: string[];
  today: string;
  restore: (day: string) => void;
}) {
  const [chosen, choose] = useState<string>();
  const text = (d: string) =>
    dayName(d.replace("-복원전", ""), today) + (d.endsWith("-복원전") ? " (되돌리기 직전)" : "");
  return (
    <details>
      <summary className="row">
        <span>
          <span className="name">저장 위치와 백업</span>
          <small>{backups.length ? "백업 " + backups.length + "개" : "아직 백업이 없어요"}</small>
        </span>
      </summary>
      <div className="row">
        <small className="path">{p.root}</small>
        <button className="btn" onClick={() => api.folder().then(set)}>폴더 바꾸기</button>
      </div>
      {backups.map((d) =>
        chosen === d ? (
          <div key={d} className="confirm">
            <span>보드를 {text(d)} 상태로 되돌려요. 지금 상태는 따로 백업해 둬요.</span>
            <div className="row">
              <button className="btn" onClick={() => choose(undefined)}>취소</button>
              <button
                className="primary"
                onClick={() => {
                  choose(undefined);
                  restore(d);
                }}
              >
                되돌리기
              </button>
            </div>
          </div>
        ) : (
          <div key={d} className="row">
            <span title={d}>{text(d)}</span>
            <button className="btn" onClick={() => choose(d)}>되돌리기…</button>
          </div>
        ),
      )}
    </details>
  );
}

export function Preferences({ p, set, updates, backups, today, restore, children }: {
  p: Prefs;
  set: (v: Prefs) => void;
  updates: ReturnType<typeof useUpdates>;
  backups: string[];
  today: string;
  restore: (day: string) => void;
  /** AI 연결. "기타" 묶음의 첫 줄에 놓인다. */
  children?: ReactNode;
}) {
  function change(patch: Partial<Prefs>) {
    void api.prefs(patch).then(set);
  }
  const check = (k: "startup" | "hints" | "morning" | "dock" | "autoUpdate") => (
    <input type="checkbox" checked={k === "startup" ? p.startup : p[k] !== false}
      onChange={(e) => change({ [k]: e.target.checked })} />
  );
  return (
    <>
      <h3>화면</h3>
      <div className="card">
        <Choice name="테마" value={p.theme as "system" | "light" | "dark"}
          options={[["system", "시스템 설정"], ["light", "밝게"], ["dark", "어둡게"]]}
          pick={(theme) => change({ theme })} />
        <div className="row">
          <span className="name">시간표 표시 시간</span>
          <span className="range">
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
                      {n}시{k === "start" ? "부터" : "까지"}
                    </option>
                  ))}
              </select>
            ))}
          </span>
        </div>
        <Choice name="빈 곳 드래그" value={p.drag}
          hint={p.drag === "pan" ? "Ctrl+드래그로 여러 개 선택" : "Space+드래그로 보드 이동"}
          options={[["pan", "보드 이동"], ["select", "여러 개 선택"]]}
          pick={(drag) => change({ drag })} />
      </div>
      <h3>자동 기능</h3>
      <div className="card">
        <Item name="Windows 시작 시 자동 실행">{check("startup")}</Item>
        <Item name="자리 비움 시 화면 가리기">
          <select value={p.idle} onChange={(e) => change({ idle: +e.target.value })}>
            {[0, 1, 5, 10, 15, 30, 60].map((n) => (
              <option key={n} value={n}>
                {n ? n + "분 뒤" : "끄기"}
              </option>
            ))}
          </select>
        </Item>
        <Item name="아침 확인" hint="밀린 할 일과 지난주 돌아보기를 보여 줘요">{check("morning")}</Item>
        <Item name="날짜·할 일 자동 인식" hint="메모 내용을 알림·시간표·체크리스트로 바꿀지 물어봐요">{check("hints")}</Item>
        <Item name="다른 프로그램 창 넣기" hint="창을 보드 위로 드래그해 잠깐 멈췄다 놓으면 들어가요">{check("dock")}</Item>
        <Item name="하루 시작 시각" hint="이때 새 보드가 열리고 어제 보드는 지난 보드로 옮겨져요">
          <input
            type="time"
            value={hh(p.boundary)}
            onChange={(e) => {
              if (e.target.value)
                change({ boundary: e.target.valueAsNumber / 60000 });
            }}
          />
        </Item>
      </div>
      <h3>기타</h3>
      <div className="card">
        {children}
        <Storage p={p} set={set} backups={backups} today={today} restore={restore} />
        <UpdateControls updates={updates} />
        <Item name="업데이트 자동 확인" hint="낮에 2시간마다 확인해 미리 받아 둬요. 설치는 직접 눌러 주세요">{check("autoUpdate")}</Item>
      </div>
    </>
  );
}
