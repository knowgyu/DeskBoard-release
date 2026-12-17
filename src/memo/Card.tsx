import { useState, useEffect, useRef } from "react";
import { Pin, Bell, MoreHorizontal, Sparkles } from "lucide-react";
import { colors, type Layout } from "../model";
import { FileText, FileSpreadsheet } from "lucide-react";
import type { Memo } from "../model";
import { api } from "../ipc";
import { Blocks, Link, markdown, toggle } from "./render";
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
export type CardProps = {
  m: Memo;
  past?: string;
  bring: () => void;
  selected: boolean;
  patch: (c: Partial<Layout>) => void;
  back?: () => void;
  remove: () => void;
  changed: (m: Memo) => void;
  edit?: () => void;
  start?: number;
  split?: () => void;
  /** 고른 메모가 둘 이상이면 묶기, 묶음에 들어 있으면 빼기. */
  join?: () => void;
  leave?: () => void;
  /** AI 연결이 켜져 있으면 "AI에 보내지 않기" 단추를 고정핀 옆에 보인다. */
  ai?: boolean;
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
  edit,
  start,
  selected,
  past,
  bring,
  patch,
  back,
  remove,
  split,
  join,
  leave,
  ai,
}: CardProps) {
  const [images, setImages] = useState<Record<string, string>>({});
  useEffect(() => {
    let live = true;
    function walk(bs: Memo["blocks"]) {
      for (const b of bs) {
        const u = b.props?.url;
        if (b.type === "image" && u?.startsWith("../images/"))
          api.image(m.id, u, past).then((src) => {
            if (live) setImages((v) => ({ ...v, [u]: src }));
          });
        if (b.children) walk(b.children);
      }
    }
    walk(m.blocks);
    return () => {
      live = false;
    };
  }, [m.blocks]);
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
  useEffect(() => {
    if (start) {
      wasEditing.current = true;
      return;
    }
    if (!wasEditing.current) return;
    wasEditing.current = false;
    const frame = requestAnimationFrame(() => {
      const body = self.current?.querySelector<HTMLElement>(".memo-body");
      if (m.h != null && body && body.scrollHeight > body.clientHeight + 2) patch({ h: null });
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
    const b = toggle(m.blocks, id);
    changed(await api.save(m, b, markdown(b, m.md)));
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
      className={start ? "edit" : ""}
      style={{
        left: m.x,
        top: m.y,
        width: m.w,
        // 편집 중에는 정한 높이를 최소로 두고 글만큼 늘어난다(코드 블록이 메모 밖으로 넘치지 않게).
        height: start ? undefined : (m.h ?? undefined),
        minHeight: start && m.h ? m.h : undefined,
        zIndex: start ? 99999 : m.z,
        background: "var(--memo-" + m.color + ")",
        color: "var(--memo-" + m.color + "-ink)",
      }}
      onDoubleClick={(e) => {
        e.stopPropagation();
        if (past) return;
        if ((e.target as Element).closest("label,button,.edit")) return;
        if (m.file) api.open(m.id).catch(() => miss(true));
        else edit?.();
      }}
    >
      {m.pinned || m.carried || (ai && m.locked) || (!past && m.alarm && !m.alarm.fired) ? (
        <div className="memo-meta">
          {m.pinned ? (
            <>
              <Pin size={14} />
              고정
            </>
          ) : (
            m.carried && since(m.home)
          )}
          {ai && m.locked && (
            <span className="no-ai" title="AI에 보내지 않는 메모">
              <NoAi size={12} />
            </span>
          )}
          {!past && m.alarm && !m.alarm.fired && (
            <button
              className="alarm-chip"
              title="알림 바꾸기"
              onClick={() => showBell(true)}
            >
              <Bell size={12} />
              {new Date(m.alarm.at).toTimeString().slice(0, 5)}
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
      {bell && !past && (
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
              걸기
            </button>
          </form>
          {m.alarm && <button onClick={() => alarm()}>알림 끄기</button>}
        </div>
      )}
      {past ? (
        <button onClick={bring}>오늘로 꺼내 오기</button>
      ) : (
        !start && (
          <div className="corners">
            {split && !m.locked && (
              <button
                className="split"
                aria-label="나누기 제안"
                title="AI로 할 일·일정·연락처 나누기"
                onClick={split}
              >
                <Sparkles />
              </button>
            )}
            <button aria-label="알림" onClick={() => showBell(!bell)}>
              <Bell />
            </button>
            {ai && (
              <button
                aria-label="AI에 보내지 않기"
                title={m.locked ? "AI에 보내지 않는 메모 · 누르면 다시 보내요" : "AI에 보내지 않기"}
                aria-pressed={m.locked}
                onClick={() => patch({ locked: !m.locked })}
              >
                <NoAi />
              </button>
            )}
            <button
              aria-label="고정"
              aria-pressed={m.pinned}
              onClick={() => patch({ pinned: !m.pinned })}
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
          {join && (
            <button onClick={join}>
              고른 메모 묶기 <kbd>Ctrl+G</kbd>
            </button>
          )}
          {leave && <button onClick={leave}>묶음에서 빼기</button>}
          {back && <button onClick={back}>맨 뒤로 보내기</button>}
          <button onClick={remove}>지우기</button>
        </div>
      )}
      {!past &&
        (["n", "e", "s", "w", "ne", "nw", "se", "sw"] as const).map((edge) => (
          <span
            key={edge}
            className="grip"
            data-edge={edge}
            title={
              edge === "se"
                ? "끌어서 크기 바꾸기 · 두 번 누르면 글에 맞는 높이"
                : undefined
            }
            onDoubleClick={(e) => {
              e.stopPropagation();
              if (edge.length === 2 && m.h != null) patch({ h: null });
            }}
          />
        ))}
      <div className="memo-body">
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
          <Entry memo={m} start={start} changed={changed} />
        ) : (
          <Blocks blocks={m.blocks} check={check} images={images} />
        )}
      </div>
    </article>
  );
}
