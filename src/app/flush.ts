import { useEffect, useRef } from "react";
// 설정 칸은 입력 중에는 초안만 바꾸고 칸을 떠날 때 저장한다. 판 클릭·Esc·설정 단추로
// 패널을 닫으면 칸이 사라져 그 저장이 빠졌다(#3, #4). 닫는 길은 모두 먼저 이걸 부른다.
type Flush = () => Promise<boolean>;
const pending = new Set<Flush>();
export function useFlush() {
  const ref = useRef<Flush>(async () => true);
  useEffect(() => {
    const f: Flush = () => ref.current();
    pending.add(f);
    return () => {
      pending.delete(f);
    };
  }, []);
  return ref;
}
/** 저장하지 않은 설정을 모두 저장한다. 하나라도 거절되면 false(이유는 그 칸에 보인다). */
export async function flushAll() {
  const r = await Promise.all([...pending].map((f) => f().catch(() => false)));
  return r.every(Boolean);
}
