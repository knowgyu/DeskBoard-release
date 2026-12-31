import { useEffect, useState } from "react";
import { keeper, RETRYING } from "../memo/keep";

/** 아무도 받지 않은 실패를 알린다. 판과 꺼낸 메모 창에 하나씩 둔다. 누르면 사라진다. */
export function Failure() {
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
  if (!error) return null;
  return (
    <div role="alert" onClick={() => setError("")}>
      {error}
    </div>
  );
}
