import { createRoot } from "react-dom/client";
import { useEffect, useState } from "react";
import { api } from "../ipc";
import { keeper, RETRYING } from "../memo/keep";
import { Board } from "./Board";
import { Safe } from "./Safe";

import "pretendard/dist/web/variable/pretendardvariable.css";
import "../../design/tokens.css";
import "../styles/main.css";

import "./theme";
function App() {
  const [error, setError] = useState("");
  useEffect(() => {
    const fail = (e: PromiseRejectionEvent) =>
      setError(typeof e.reason === "string" ? e.reason : "저장할 수 없어요");
    window.addEventListener("unhandledrejection", fail);
    // 막혔던 저장이 끝나면 안내도 거둔다.
    const off = keeper.onRecovered(() => setError((e) => (e === RETRYING ? "" : e)));
    return () => {
      off();
      window.removeEventListener("unhandledrejection", fail);
    };
  }, []);
  return (
    <>
      <Safe>
        <Board />
      </Safe>
      {error && (
        <div role="alert" onClick={() => setError("")}>
          {error}
        </div>
      )}
    </>
  );
}
createRoot(document.getElementById("root")!).render(<App />);
new PerformanceObserver((list) => {
  for (const e of list.getEntries())
    if (e.name === "first-contentful-paint")
      api.metric("paint", performance.timeOrigin + e.startTime);
}).observe({ type: "paint", buffered: true });
