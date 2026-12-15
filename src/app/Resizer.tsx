import { useState } from "react";

/** 패널 너비. 끌어서 바꾼 값은 이 PC의 localStorage에 남는다. */
export function useWidth(key: string, initial: number, min: number, max: number) {
  const read = () => {
    const n = Number(localStorage.getItem("width:" + key));
    return n >= min && n <= max ? n : initial;
  };
  const [width, set] = useState(read);
  const clamp = (n: number) => Math.round(Math.min(max, Math.max(min, n)));
  return {
    width,
    set: (n: number, save = true) => {
      const v = clamp(n);
      set(v);
      if (save) localStorage.setItem("width:" + key, String(v));
    },
    reset: () => {
      localStorage.removeItem("width:" + key);
      set(initial);
    },
  };
}

/**
 * 패널 안쪽 가장자리의 손잡이. side는 손잡이가 붙는 쪽이다.
 * 왼쪽 패널은 오른쪽 가장자리("right"), 오른쪽 패널은 왼쪽 가장자리("left")를 끈다.
 * 두 번 누르면 처음 너비로 돌아간다.
 */
export function Resizer({
  side,
  width,
}: {
  side: "left" | "right";
  width: ReturnType<typeof useWidth>;
}) {
  return (
    <div
      className={"resizer " + side}
      role="separator"
      aria-orientation="vertical"
      aria-label="패널 너비 바꾸기"
      title="끌어서 너비 바꾸기 · 두 번 누르면 처음 너비"
      onDoubleClick={(e) => {
        e.stopPropagation();
        width.reset();
      }}
      onPointerDown={(e) => {
        if (e.button) return;
        e.preventDefault();
        e.stopPropagation();
        const el = e.currentTarget;
        const x = e.clientX,
          w = width.width;
        const dir = side === "right" ? 1 : -1;
        if (e.isTrusted) el.setPointerCapture(e.pointerId);
        el.classList.add("active");
        el.onpointermove = (p) => width.set(w + (p.clientX - x) * dir, false);
        el.onpointerup = (p) => {
          el.onpointermove = el.onpointerup = null;
          el.classList.remove("active");
          width.set(w + (p.clientX - x) * dir);
        };
      }}
    />
  );
}
