import { alarmText } from "../dates";
import { useImages } from "./images";
import { useState, useEffect, useRef } from "react";
import { Pin, Bell, MoreHorizontal, Sparkles } from "lucide-react";
import { colors, type Layout } from "../model";
import { FileText, FileSpreadsheet } from "lucide-react";
import type { Memo } from "../model";
import { api } from "../ipc";
import { copyImage, imageOf } from "./clip";
import { Blocks, Link } from "./render";
import { check as checkOff } from "./check";
import { caretAt, type Caret } from "./caret";
import { modes, type Mode } from "../board/align";
import { Entry } from "../editor/Entry";
/** 1234567 → "1.2 MB" */
export function bytes(n: number) {
  const units = ["B", "KB", "MB", "GB"];
  let i = 0;
  while (n >= 1024 && i < units.length - 1) {
    n /= 1024;
    i++;
  }
  return (i ? n.toFixed(n < 10 ? 1 : 0) : n) + " " + units[i];
}
/** 이월된 메모에 "12/11부터"처럼 처음 쓴 날을 보인다. */
export function since(home: string) {
  const [, m, d] = home.split("-").map(Number);
  return m + "/" + d + "부터";
}
/** 글 높이가 LONG을 넘으면 메모 높이를 SHORT에서 멈추고 안에서 스크롤한다. */
export const LONG = 640;
export const SHORT = 480;
export type CardProps = {
  m: Memo;
  past?: string;
  arrange: (mode: Mode) => void;
  selectionCount: number;
  blocked: () => void;
  bring: () => void;
  selected: boolean;
  /** 찾기·알림으로 데려와 잠깐 맨 앞에 보이는 메모. */
  raised?: boolean;
  patch: (c: Partial<Layout>) => void;
  back?: () => void;
  remove: () => void;
  changed: (m: Memo) => void;
  /** 체크박스를 누른 뒤(되돌리기 기록용). */
  checked?: (block: string) => void;
  edit?: () => void;
  start?: number;
  split?: () => void;
  /** 고른 메모가 둘 이상이면 묶기, 묶음에 들어 있으면 빼기. */
  join?: () => void;
  leave?: () => void;
};
/** AI 반짝이에 사선을 그은 아이콘: 이 메모는 AI에 보내지 않는다. */
export function NoAi(props: { size?: number }) {
  return (
    <Sparkles {...props}>
      <path d="m3 3 18 18" />
    </Sparkles>
  );
}
export function Card({
  m,
  changed,
  checked,
  edit,
  start,
  selected,
  raised,
  past,
  bring,
  blocked,
  arrange,
  selectionCount,
  patch,
  back,
  remove,
  split,
  join,
  leave,
}: CardProps) {
  const images = useImages(m.id, m.blocks, past);
  const [bell, showBell] = useState(false);
  const [time, setTime] = useState("");
  function alarm(at?: Date) {
    showBell(false);
    patch({ alarm: at ? { at: at.toISOString(), fired: false } : null });
  }
  /** "16:00" → 오늘 16시. 이미 지났으면 내일 16시. */
  function alarmAt(hhmm: string) {
    const [h, min] = hhmm.split(":").map(Number);
    if (Number.isNaN(h) || Number.isNaN(min)) return;
    const at = new Date();
    at.setHours(h, min, 0, 0);
    if (at.getTime() <= Date.now()) at.setDate(at.getDate() + 1);
    alarm(at);
  }
  const [menu, toggleMenu] = useState(false);
  const self = useRef<HTMLElement>(null);
  // 편집을 마쳤는데 글이 정한 높이보다 길어졌으면, 높이를 글에 맞춘다(안에서 스크롤되지 않게).
  const wasEditing = useRef(false);
  /** 두 번 눌러 편집을 시작한 자리. Enter·F2로 시작하면 비어 있다. */
  const pressed = useRef<Caret>();
  // 안에서 스크롤하던 긴 메모는 편집할 때도 그 높이를 지킨다. 편집을 시작하는 순간에만 잰다.
  const long = useRef(false);
  const scrolled = useRef(0);
  const seen = useRef<number>();
  if (seen.current !== start) {
    seen.current = start;
    const body = start ? self.current?.querySelector(".memo-body") : undefined;
    if (start) long.current = !!body && m.h != null && m.h >= SHORT && body.scrollHeight > LONG;
    if (start) scrolled.current = body?.scrollTop ?? 0;
  }
  // 긴 메모를 내려 보다가 편집을 시작하면 보던 자리에 둔다(편집기가 뜨며 맨 위로 가는 것을 되돌린다).
  useEffect(() => {
    const top = scrolled.current;
    const body = self.current?.querySelector(".memo-body");
    if (!start || !long.current || !top || !body) return;
    let frame = 0;
    let held = 0;
    const stop = () => cancelAnimationFrame(frame);
    const hold = () => {
      if (body.querySelector(".bn-editor") && body.scrollHeight > top) {
        body.scrollTop = top;
        held++;
      }
      if (held < 15) frame = requestAnimationFrame(hold);
    };
    hold();
    const names = ["wheel", "pointerdown", "keydown"];
    names.forEach((n) => addEventListener(n, stop, true));
    return () => {
      stop();
      names.forEach((n) => removeEventListener(n, stop, true));
    };
  }, [start]);
  useEffect(() => {
    if (start) {
      wasEditing.current = true;
      return;
    }
    if (!wasEditing.current) return;
    wasEditing.current = false;
    pressed.current = undefined;
    const frame = requestAnimationFrame(() => {
      const body = self.current?.querySelector<HTMLElement>(".memo-body");
      if (m.editLock || m.h == null || !body || body.scrollHeight <= body.clientHeight + 2) return;
      // 다 보이게 늘리되, 아주 긴 글은 정한 높이에 두고 안에서 스크롤한다.
      if (body.scrollHeight <= LONG) patch({ h: null });
      else if (m.h < SHORT) patch({ h: SHORT });
    });
    return () => cancelAnimationFrame(frame);
  }, [start]);
  // 메뉴·알림 창은 그 밖을 누르면 닫힌다(오른쪽 클릭으로 연 경우 포커스가 없어 blur로는 안 닫혔다).
  useEffect(() => {
    if (!menu && !bell) return;
    function away(e: PointerEvent) {
      const t = e.target as Element;
      if (t.closest(".menu") && self.current?.contains(t)) return;
      if (t.closest("[aria-label=메뉴],[aria-label=알림],.alarm-chip") && self.current?.contains(t)) return;
      toggleMenu(false);
      showBell(false);
    }
    addEventListener("pointerdown", away, true);
    return () => removeEventListener("pointerdown", away, true);
  }, [menu, bell]);
  const [missing, miss] = useState(false);
  useEffect(() => {
    if (m.file && !past)
      api.path(m.id).then(
        () => miss(false),
        () => miss(true),
      );
  }, [m.id]);

  async function check(id: string) {
    if (past) return;
    if (m.editLock) return blocked();
    await checkOff(m, id, changed, () => checked?.(id));
  }
  return (
    <article
      ref={self}
      data-id={m.id}
      data-selected={selected}
      onContextMenu={(e) => {
        e.preventDefault();
        if (!past) toggleMenu(true);
      }}
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget)) {
          toggleMenu(false);
          showBell(false);
        }
      }}
      data-color={m.color}
      className={start ? (long.current ? "edit long" : "edit") : ""}
      style={{
        left: m.x,
        top: m.y,
        width: m.w,
        // 편집 중에는 정한 높이를 최소로 두고 글만큼 늘어난다(코드 블록이 메모 밖으로 넘치지 않게).
        height: start && !long.current ? undefined : (m.h ?? undefined),
        minHeight: start && !long.current && m.h ? m.h : undefined,
        zIndex: start ? 99999 : raised ? 100000 : m.z,
        background: "var(--memo-" + m.color + ")",
        color: "var(--memo-" + m.color + "-ink)",
      }}
      onDoubleClick={(e) => {
        e.stopPropagation();
        if (past) return;
        if ((e.target as Element).closest("label,button,.edit")) return;
        if (m.file) api.open(m.id).catch(() => miss(true));
        else if (m.slide) return;
        else if (m.editLock) blocked();
        else {
          const body = self.current?.querySelector(".memo-body");
          pressed.current = body ? caretAt(body, e.clientX, e.clientY) : undefined;
          edit?.();
        }
      }}
    >
      {m.editLock || m.pinned || m.carried || m.locked || (!past && m.alarm && !m.alarm.fired) ? (
        <div className="memo-meta">
          {m.editLock && <span title="수정하려면 메뉴에서 잠금을 풀어 주세요">편집 잠금</span>}
          {m.pinned ? (
            <>
              <Pin size={14} />
              고정
            </>
          ) : (
            m.carried && since(m.home)
          )}
          {m.locked && (
            <span className="no-ai" title="AI에 보내지 않는 메모">
              <NoAi size={12} />{m.lockedBy === "auto" && "자동 제외"}
            </span>
          )}
          {!past && m.alarm && !m.alarm.fired && (
            <button
              className="alarm-chip"
              title="알림 변경"
              onClick={() => m.editLock ? blocked() : showBell(true)}
            >
              <Bell size={12} />
              {alarmText(new Date(m.alarm.at))}
            </button>
          )}
        </div>
      ) : (
        // 쓴 시각은 늘 보이면 시선을 뺏어서, 마우스를 올릴 때만 위 여백에 보인다.
        <time className="stamp">
          {new Date(m.edited).toLocaleTimeString("ko-KR", {
            hour: "2-digit",
            minute: "2-digit",
            hour12: false,
          })}
        </time>
      )}
      {bell && !past && !m.editLock && (
        <div className="menu ui-label">
          {[10, 30, 60].map((n) => (
            <button
              key={n}
              onClick={() => alarm(new Date(Date.now() + n * 60000))}
            >
              {n === 60 ? "1시간 뒤" : n + "분 뒤"}
            </button>
          ))}
          <form
            className="row"
            onSubmit={(e) => {
              e.preventDefault();
              alarmAt(time);
            }}
          >
            <input
              type="time"
              aria-label="시간 정하기"
              value={time}
              onChange={(e) => setTime(e.target.value)}
            />
            <button type="submit" disabled={!time}>
              설정
            </button>
          </form>
          {m.alarm && <button onClick={() => alarm()}>알림 끄기</button>}
        </div>
      )}
      {past ? (
        <button onClick={bring}>오늘 보드로 가져오기</button>
      ) : (
        !start && (
          <div className="corners">
            {split && !m.pinned && !m.torn && !m.editLock && !m.locked && (
              <button
                className="split"
                aria-label="나누기 제안"
                title="AI로 할 일·일정·연락처 나누기"
                onClick={split}
              >
                <Sparkles />
              </button>
            )}
            <button aria-label="알림" onClick={() => m.editLock ? blocked() : showBell(!bell)}>
              <Bell />
            </button>
            {/* AI 연결 여부와 상관없이 보인다: 미리 걸어 두면 나중에 AI를 켜도 보내지 않는다. */}
            <button
              aria-label="AI에 보내지 않기"
              title={m.locked ? "AI에 보내지 않는 메모 · 누르면 제외를 풀어요" : "AI에 보내지 않기"}
              aria-pressed={m.locked}
              onClick={() => {
                if (!m.locked) return patch({ locked: true });
                if (m.lockedBy === "auto" && !window.confirm("민감한 정보가 있을 수 있어요. 이 메모를 AI에 보내도 될까요?")) return;
                api.releaseSensitive(m.id).catch(() => window.alert("메모를 다시 연 뒤 확인해 주세요."));
              }}
            >
              <NoAi />
            </button>
            <button
              aria-label="고정"
              aria-pressed={m.pinned}
              onClick={() => m.editLock ? blocked() : patch({ pinned: !m.pinned })}
            >
              <Pin />
            </button>
            <button aria-label="메뉴" onClick={() => toggleMenu(!menu)}>
              <MoreHorizontal />
            </button>
          </div>
        )
      )}
      {menu && (
        <div className="menu ui-label" onClick={() => toggleMenu(false)}>
          {m.slide && <button onClick={() => {
            const url = imageOf(m);
            if (url) api.imageBlob(m.id, url, past).then(copyImage).catch(() => window.alert("이미지를 복사할 수 없어요."));
          }}>이미지로 복사</button>}
          <button aria-label="편집 잠금" aria-pressed={!!m.editLock} onClick={() => patch({ editLock: !m.editLock })}>
            {m.editLock ? "편집 잠금 풀기" : "편집 잠금"}
          </button>
          {!m.editLock && <>
          <div>
            {colors.map((color) => (
              <button
                key={color}
                aria-label={color}
                style={{ background: "var(--memo-" + color + ")" }}
                onClick={() => patch({ color })}
              />
            ))}
          </div>
          {selectionCount >= 2 && (
            <select aria-label="여러 메모 정렬" defaultValue=""
              onClick={e => e.stopPropagation()}
              onChange={e => { arrange(e.target.value as Mode); toggleMenu(false); }}>
              <option disabled value="">정렬 및 크기 맞춤</option>
              {(Object.keys(modes) as Mode[]).filter(k => selectionCount >= 3 || (k !== "across" && k !== "down"))
                .map(k => <option key={k} value={k}>{modes[k]}</option>)}
            </select>
          )}
          {join && (
            <button onClick={join}>
              선택한 메모 묶기 <kbd>Ctrl+G</kbd>
            </button>
          )}
          {leave && <button onClick={leave}>묶음에서 빼기</button>}
          {back && <button onClick={back}>맨 뒤로 보내기</button>}
          <button onClick={remove}>삭제</button>
          </>}
        </div>
      )}
      {!past && !m.editLock &&
        (["n", "e", "s", "w", "ne", "nw", "se", "sw"] as const).map((edge) => (
          <span
            key={edge}
            className="grip"
            data-edge={edge}
            title={
              edge === "se"
                ? "드래그해 크기 조절 · 더블클릭하면 글에 맞는 높이로"
                : undefined
            }
            onDoubleClick={(e) => {
              e.stopPropagation();
              if (edge.length === 2 && m.h != null) patch({ h: null });
            }}
          />
        ))}
      <div className="memo-body">
        {m.slide && <small className="memo-meta slide-label" title="Ctrl+C로 복사하면 PowerPoint에서 편집할 수 있어요">PowerPoint · 슬라이드 {m.slides ?? 1}장</small>}
        {m.kind === "link" && !start ? (
          <Link href={m.url!}>{m.url}</Link>
        ) : m.file ? (
          <>
            {/xlsx?$/i.test(m.file.name) ? <FileSpreadsheet /> : <FileText />}{" "}
            {m.file.name} · {bytes(m.file.size)}
            {missing && (
              <div>
                파일을 찾을 수 없음
                <br />
                {m.file.path}
              </div>
            )}
          </>
        ) : start ? (
          <Entry memo={m} start={start} at={pressed.current} changed={changed} />
        ) : (
          <Blocks blocks={m.blocks} check={check} images={images} />
        )}
      </div>
    </article>
  );
}
