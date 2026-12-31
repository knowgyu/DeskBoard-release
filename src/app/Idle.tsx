import { useState, useEffect } from "react";
import { api } from "../ipc";
import "../styles/idle.css";
export function Idle() {
  const [active, set] = useState(false);
  useEffect(() => {
    const p = api.on<boolean>("idle", set);
    void api.isIdle().then(set);
    const stop = (e: PointerEvent) =>
      (e.target as Element).closest(".ringing")?.classList.remove("ringing");
    addEventListener("pointerdown", stop, true);
    return () => {
      removeEventListener("pointerdown", stop, true);
      void p.then((f) => f());
    };
  }, []);
  useEffect(() => {
    if (!active) return;
    function clear(e: Event) {
      if (e instanceof PointerEvent && !e.movementX && !e.movementY) return;
      set(false);
      void api.awake();
    }
    addEventListener("pointermove", clear);
    addEventListener("keydown", clear);
    return () => {
      removeEventListener("pointermove", clear);
      removeEventListener("keydown", clear);
    };
  }, [active]);
  return active ? <div className="idle">자리 비움</div> : null;
}
