import { useEffect, useRef, useState } from "react";
import { Home, Keyboard, Minus, Plus, Sparkles } from "lucide-react";
import { fit } from "../board/view";
import { paste, takeBeside } from "../desk/clipboard";
import { LOCKED, useDesk } from "../desk/desk";
import { groupActions } from "../desk/groups";
import { press } from "../desk/keys";
import { useLift } from "../desk/lift";
import { memoActions } from "../desk/memos";
import { usePointer } from "../desk/pointer";
import { todoActions } from "../desk/todos";
import { useVisible } from "../desk/visible";
import { wheel } from "../desk/wheel";
import { api } from "../ipc";
import { keeper } from "../memo/keep";
import { flushAll } from "./flush";
import { dayText } from "../dates";
import { onPasteBeside } from "../signals";
import { Archive } from "./Archive";
import { Cards } from "./Cards";
import { Band, SplitPanel, useAi } from "./Assist";
import { Docks, useDocks } from "./Docks";
import { AnswerCard, FindBox, useFind } from "./Find";
import { Frames } from "./Groups";
import { Idle } from "./Idle";
import { Morning } from "./Morning";
import { Notices } from "./Notices";
import { Offers, useOffers } from "./Offers";
import { useUpdates } from "./Preferences";
import { Schedule } from "./Schedule";
import { SettingsButton, SettingsPanel, useSettings } from "./SettingsPanel";
import { Shortcuts } from "./Shortcuts";
import { Title } from "./Title";

/** 판 창. 상태는 desk가, 하는 일은 desk/의 기능들이 갖고, 여기서는 잇고 그리기만 한다. */
export function Board() {
  const desk = useDesk();
  const { day, past, prefs, cal, history, v, z, say, focus, select, edit } = desk;
  const memos = memoActions(desk);
  const groups = groupActions(desk);
  const todos = todoActions(desk, memos);
  const offers = useOffers(desk);
  const { visible, edges, folded } = useVisible(desk);
  const pointer = usePointer(desk, memos, visible);
  const updates = useUpdates();
  const settings = useSettings();
  const [side, expand] = useSide();
  const find = useFind(desk, () => expand(true));
  const ai = useAi(day?.today);
  const [splitting, splitFor] = useState<string>();
  const bands = useLift(desk, !!day && !past && !splitting);
  const dock = useDocks({ v, today: !!day && !past, say, raised: desk.raised });
  const [keys, showKeys] = useState(false);

  // 앱을 끄거나 업데이트하기 전: 쓰던 글과 설정을 저장하고 알린다.
  const leave = useRef(async () => {});
  leave.current = async () => {
    edit(undefined);
    await new Promise((r) => setTimeout(r, 50));
    await Promise.all([flushAll(), keeper.settle(), desk.settle()]);
  };
  useEffect(() => {
    const off = api.on("leaving", () => void leave.current().finally(api.left));
    return () => void off.then((f) => f());
  }, []);
  async function archive(op: string, date = "", id?: string) {
    await desk.settle();
    await api.archive(op, date, id);
    // 판이 통째로 바뀌면 전에 하던 일은 되돌릴 수 없다.
    if (op !== "bring") history.forget();
    settings.set(false);
    await desk.go();
    await desk.calendar();
  }
  useEffect(() => {
    if (day) void desk.calendar();
  }, [day?.day, day?.memos.length, settings.mounted]);
  useEffect(() => {
    if (updates.status?.ready) say("새 버전 " + updates.status.ready + " · 설정에서 설치할 수 있어요");
  }, [updates.status?.ready]);
  useEffect(() => {
    // 메모 밖을 누르면 편집을 끝낸다.
    const outside = (e: PointerEvent) =>
      !(e.target as Element).closest(".edit,.bn-container,[data-portal],.mantine-Popover-dropdown") && edit(undefined);
    // 그리는 범위를 창 크기에 맞춘다.
    const resize = () => desk.set((d) => d && { ...d });
    addEventListener("pointerdown", outside, true);
    addEventListener("resize", resize);
    return () => {
      removeEventListener("pointerdown", outside, true);
      removeEventListener("resize", resize);
    };
  }, []);
  // 창에 한 번만 걸고, 놓을 때는 지금 화면의 자리를 쓴다(#17).
  const dropped = useRef<(paths: string[], at: { x: number; y: number }) => void>(() => {});
  dropped.current = (paths, at) => void (past || memos.files(paths, desk.point(at.x, at.y)));
  useEffect(() => {
    const off = api.drop((paths, at) => dropped.current(paths, at));
    return () => void off.then((f) => f());
  }, []);
  // 입력은 늘 지금 화면의 상태로 다룬다.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) =>
      press(e, { desk, memos, groups, find, folded, help: showKeys, closeSettings: settings.close });
    const onPaste = (e: ClipboardEvent) => paste(e, desk, memos);
    const onWheel = (e: WheelEvent) => wheel(e, desk);
    const offFiles = onPasteBeside((id) => takeBeside(id, desk, memos));
    addEventListener("keydown", onKey);
    addEventListener("paste", onPaste);
    addEventListener("wheel", onWheel, { passive: false });
    return () => {
      offFiles();
      removeEventListener("keydown", onKey);
      removeEventListener("paste", onPaste);
      removeEventListener("wheel", onWheel);
    };
  });

  if (!day) return null;
  const { selected, editing } = desk;
  const show = (id: string) => {
    focus(id);
    select([id]);
  };
  const tidy = () => void ai.request().catch((e) => say(String(e)));
  const aiPanel = { reload: desk.reload, history, glow: desk.glow };
  const selectionCount = desk.writable(selected).length;
  return (
    <>
      <Title day={day.day}>
        {past && (
          <button style={{ width: "auto" }} onClick={() => desk.go()}>
            오늘로 돌아가기
          </button>
        )}
        {cal.undo && !past && !desk.touched && (
          <button
            style={{ width: "auto" }}
            title="지난 보드로 옮겨진 어제 메모를 원래 자리에 다시 가져와요"
            onClick={() => archive("undo")}
          >
            어제 보드 되살리기
          </button>
        )}
        <FindBox find={find} aiReady={ai.ready} />
        {!past && ai.ready && (
          <button
            aria-label="아침 정리 제안"
            disabled={ai.tidy?.busy || !!splitting}
            title={ai.tidy?.busy ? "정리하는 중…" : ai.tidy?.failed ? "AI 정리 다시 시도" : ai.tidy ? "오늘 정리 제안 다시 보기" : "AI로 어제 메모 정리하기"}
            onClick={tidy}
          >
            <Sparkles />
          </button>
        )}
        <SettingsButton panel={settings} updates={updates} />
      </Title>
      <Idle />
      <AnswerCard find={find} go={desk.go} />
      {!past && <Schedule start={prefs?.start} end={prefs?.end} day={day} focus={focus} />}
      {!past && !splitting && (
        // 설정을 여는 동안 띠의 펼친 목록은 숨기고, 닫으면 그대로 돌아온다(#8).
        <div ref={bands} className={"band-stack" + (settings.open ? " quiet" : "")}>
          <Notices
            key={"notices" + day.today}
            today={day.today}
            alarms={day.memos.map((m) => m.alarm?.at).join()}
            go={show}
            open={(d) => void desk.go(d)}
          />
          <Band key={day.today} opened={ai.opened} request={tidy} data={ai.tidy} setData={ai.setTidy} pack={memos.pack} {...aiPanel} />
          {prefs?.morning !== false && (
            <Morning today={day.today} aiReady={ai.ready} go={show} split={todos.split} schedule={todos.schedule} note={todos.week} />
          )}
        </div>
      )}
      {splitting && !past && <SplitPanel id={splitting} close={() => splitFor(undefined)} {...aiPanel} />}
      <Offers {...offers} />
      <Archive data={cal} day={day} visit={desk.visit} go={desk.go} open={side} toggle={() => expand(!side)} hits={find.all && find.query ? find.hits : undefined} />
      <SettingsPanel
        panel={settings}
        prefs={prefs}
        set={desk.setPrefs}
        updates={updates}
        backups={cal.backups}
        today={day.today}
        restore={(d) => archive("restore", d)}
      />
      <main
        style={{ backgroundPosition: v.x + "px " + v.y + "px", backgroundSize: 28 * z + "px " + 28 * z + "px" }}
        onPointerMove={(e) => (desk.mouse.current = { x: e.clientX, y: e.clientY })}
        onPointerDown={pointer.down}
        onDoubleClick={(e) => {
          if (past) return;
          const t = e.target as HTMLElement;
          const at = desk.point(e.clientX, e.clientY);
          if (t === e.currentTarget) return void memos.create(at);
          // 묶음 틀 안 빈 곳을 두 번 누르면 그 묶음에 새 메모가 생긴다.
          const group = t.classList.contains("group-frame") && t.dataset.group;
          if (group && !folded.has(group)) void memos.create(at).then((m) => desk.patch([{ id: m.id, group }]));
        }}
      >
        {!day.memos.length && !past && <span className="empty ui-body">빈 곳을 더블클릭해 첫 메모를 남겨 보세요</span>}
        <div style={{ transformOrigin: "0 0", transform: "translate(" + v.x + "px," + v.y + "px) scale(" + z + ")" }}>
          <Frames
            groups={day.groups ?? []}
            memos={day.memos}
            drawn={visible}
            fold={groups.fold}
            past={past}
            rename={groups.rename}
            ungroup={groups.ungroup}
          />
          <Docks {...dock} zoom={z} />
          <Cards
            memos={visible}
            look={(m) => {
              const chosen = selected.includes(m.id);
              return {
                past: past ? day.day : undefined,
                selected: chosen || find.hits.some((h) => h.id === m.id && h.day === day.day),
                raised: desk.raised?.id === m.id,
                selectionCount: chosen ? selectionCount : 0,
                start: editing?.id === m.id ? editing.start : undefined,
                joins: !past && selected.length > 1 && chosen,
                leaves: !past && !!m.group,
                splits: ai.ready && !!m.pasted && m.md.length > 500,
              };
            }}
            actions={{
              bring: (id) => archive("bring", day.day, id),
              arrange: memos.arrange,
              blocked: () => say(LOCKED),
              patch: (id, c) => {
                if (c.editLock) {
                  edit(undefined);
                  offers.close();
                }
                desk.patch([{ id, ...c }]).catch((err) => say(String(err)));
              },
              back: (id) => memos.order([id], true),
              remove: (id) => memos.remove([id]),
              edit: (id) => edit({ id, start: performance.now() }),
              changed: desk.changed,
              checked: memos.checked,
              group: () => groups.group(selected),
              leave: groups.leave,
              split: splitFor,
            }}
          />
        </div>
        {pointer.box && (
          <div className="marquee" style={{ left: pointer.box.x, top: pointer.box.y, width: pointer.box.w, height: pointer.box.h }} />
        )}
        {pointer.lines.map((l) => (
          <i key={l.axis} className={"guide " + l.axis} style={l.axis === "x" ? { left: l.at * z + v.x } : { top: l.at * z + v.y }}>
            {l.gap ? "24" : ""}
          </i>
        ))}
        {Array.from(edges).map((e) => (
          <i
            key={e}
            className="edge"
            style={{ [e]: e === "top" ? 50 : 2, ...(["top", "bottom"].includes(e) ? { left: "50%" } : { top: "50%" }) }}
          />
        ))}
      </main>
      {keys && <Shortcuts drag={prefs?.drag ?? "pan"} close={() => showKeys(false)} />}
      {desk.rolling && (
        <div className="rolling ui-label" role="status">
          <i />
          {dayText(desk.rolling)}로 넘어가는 중
        </div>
      )}
      {desk.said && <div className="said ui-label" role="status">{desk.said}</div>}
      <nav className="panel ui-label">
        <button aria-label="홈으로" onClick={() => desk.view(fit([...day.memos, ...dock.docks.map((d) => ({ ...d.box, torn: null }))]))}>
          <Home />
        </button>
        <button aria-label="축소" onClick={() => desk.zoom(z - 0.1)}>
          <Minus />
        </button>
        {Math.round(z * 100)}%
        <button aria-label="확대" onClick={() => desk.zoom(z + 0.1)}>
          <Plus />
        </button>
        <button disabled={past} onClick={() => memos.create(desk.middle())}>
          <Plus />새 메모
        </button>
        <button aria-label="단축키" title="단축키 (Ctrl+/)" onClick={() => showKeys(true)}>
          <Keyboard />
        </button>
      </nav>
    </>
  );
}

/** 지난 판 패널의 접힘. 다시 켜도 남고, 처음에는 창이 좁으면 접는다. */
function useSide() {
  const [open, set] = useState(() => {
    const saved = localStorage.getItem("open:archive");
    return saved ? saved === "1" : innerWidth >= 960;
  });
  useEffect(() => {
    const resize = () => innerWidth < 960 && set(false);
    addEventListener("resize", resize);
    return () => removeEventListener("resize", resize);
  }, []);
  const expand = (on: boolean) => {
    localStorage.setItem("open:archive", on ? "1" : "0");
    set(on);
  };
  return [open, expand] as const;
}
