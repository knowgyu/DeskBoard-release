import { createRoot } from "react-dom/client";
import { api } from "../ipc";
import { Board } from "./Board";
import { Failure } from "./Failure";
import { Safe } from "./Safe";

import "pretendard/dist/web/variable/pretendardvariable.css";
import "../../design/tokens.css";
import "../styles/main.css";

import "./theme";
function App() {
  return (
    <>
      <Safe>
        <Board />
      </Safe>
      <Failure />
    </>
  );
}
createRoot(document.getElementById("root")!).render(<App />);
new PerformanceObserver((list) => {
  for (const e of list.getEntries())
    if (e.name === "first-contentful-paint")
      void api.metric("paint", performance.timeOrigin + e.startTime);
}).observe({ type: "paint", buffered: true });
