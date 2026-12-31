import { useEffect, useRef, useState } from "react";
import { Copy, Minus, Pin, Square, X } from "lucide-react";
import { api } from "../ipc";
import icon from "../icon.svg";

/** 직접 그린 제목 표시줄: 끌기, 상단 고정, 최소화, 최대화, 닫기 (FR-07, FR-43). */
export function Title({ day, children }: { day: string; children: React.ReactNode }) {
  const [pin, set] = useState(false);
  const [maxed, setMaxed] = useState(false);
  const hover = useRef<number>();
  const max = useRef<HTMLButtonElement>(null),
    drag = useRef<HTMLDivElement>(null);
  useEffect(() => {
    void api.control("state").then(set);
    const off = api.on<boolean>("pin_changed", set);
    const update = () => {
      void api.maximized().then(setMaxed);
      void api.regions(
        [max, drag].map((ref) => {
          const r = ref.current!.getBoundingClientRect();
          return [r.left, r.top, r.right, r.bottom].map((x) =>
            Math.round(x * devicePixelRatio),
          );
        }),
      );
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(drag.current!);
    window.addEventListener("resize", update);
    return () => {
      observer.disconnect();
      void off.then((f) => f());
      window.removeEventListener("resize", update);
    };
  }, []);
  return (
    <header>
      <div
        ref={drag}
        className="title"
        onDoubleClick={() => api.control("max")}
        onMouseDown={(e) => {
          if (e.button === 0 && e.detail === 1) void api.control("move");
        }}
      >
        <img src={icon} width={24} />
        <b className="ui-title">DeskBoard</b>
        <span className="ui-label">
          {new Date(day + "T12:00").toLocaleDateString("ko-KR", {
            month: "long",
            day: "numeric",
            weekday: "long",
          })}
        </span>
      </div>
      {children}
      <button
        aria-label="상단 고정"
        aria-pressed={pin}
        onClick={() => api.control("pin").then(set)}
      >
        <Pin />
      </button>
      <button aria-label="최소화" onClick={() => api.control("min")}>
        <Minus />
      </button>
      <button
        aria-label={maxed ? "이전 크기로" : "최대화"}
        ref={max}
        onClick={() => {
          clearTimeout(hover.current);
          void api.control("max");
        }}
        onPointerEnter={(e) => {
          // Q48: WebView2 takes the hit test, so Windows never sees HTMAXBUTTON on hover.
          if (e.buttons) return;
          hover.current = window.setTimeout(() => api.snap(), 500);
        }}
        onPointerLeave={() => clearTimeout(hover.current)}
      >
        {maxed ? <Copy style={{ transform: "scaleX(-1)" }} /> : <Square />}
      </button>
      <button aria-label="닫기" onClick={() => api.control("close")}>
        <X />
      </button>
    </header>
  );
}
