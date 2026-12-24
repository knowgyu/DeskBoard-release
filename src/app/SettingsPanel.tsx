import { useEffect, useRef, useState } from "react";
import { Settings, X } from "lucide-react";
import { api, type Prefs } from "../ipc";
import { AiPrefs } from "./Assist";
import { flushAll } from "./flush";
import { duration } from "../desk/motion";
import { Preferences, type useUpdates } from "./Preferences";

type Updates = ReturnType<typeof useUpdates>;
/** 설정 패널 여닫기. 닫히는 동안(dur-fast) 패널은 흐려지며 클릭을 통과시키고, 끝나면 사라진다(#12). */
export function useSettings() {
  const [mounted, show] = useState(false);
  const [leaving, fading] = useState(false);
  const away = useRef<number>();
  function set(on: boolean) {
    clearTimeout(away.current);
    const ms = duration("--dur-fast");
    const fade = !on && ms > 0;
    fading(fade);
    if (!fade) return show(on);
    away.current = window.setTimeout(() => {
      fading(false);
      show(false);
    }, ms);
  }
  // 닫기 전에 칸에 남은 설정을 저장한다. 저장이 거절되면 이유가 보이도록 열어 둔다(#3, #4).
  const close = () => void flushAll().then((ok) => ok && set(false));
  useEffect(() => {
    const off = api.on("settings", () => set(true));
    // 판이나 다른 곳을 누르면 닫는다.
    const outside = (e: PointerEvent) => !(e.target as Element).closest(".settings,[aria-label=설정]") && close();
    addEventListener("pointerdown", outside, true);
    return () => {
      void off.then((f) => f());
      removeEventListener("pointerdown", outside, true);
    };
  }, []);
  const open = mounted && !leaving;
  return { mounted, leaving, open, set, close, toggle: () => (open ? close() : set(true)) };
}
type Panel = ReturnType<typeof useSettings>;

export function SettingsButton({ panel, updates }: { panel: Panel; updates: Updates }) {
  const ready = updates.status?.ready;
  return (
    <button aria-label="설정" className={ready ? "update-ready" : ""} title={ready ? "새 버전 " + ready + " 설치 가능" : "설정"} onClick={panel.toggle}>
      <Settings />
    </button>
  );
}

export function SettingsPanel({ panel, prefs, ...rest }: {
  panel: Panel;
  prefs?: Prefs;
  set: (p: Prefs) => void;
  updates: Updates;
  backups: string[];
  today: string;
  restore: (day: string) => void;
}) {
  if (!panel.mounted) return null;
  return (
    <section className={"panel settings ui-body" + (panel.leaving ? " closing" : "")}>
      <div className="row head">
        <b className="ui-title">설정</b>
        <button aria-label="설정 닫기" title="닫기" onClick={panel.close}>
          <X />
        </button>
      </div>
      {prefs && (
        <Preferences p={prefs} {...rest}>
          <AiPrefs />
        </Preferences>
      )}
    </section>
  );
}
