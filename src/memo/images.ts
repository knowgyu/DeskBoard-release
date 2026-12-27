import { useEffect, useRef, useState } from "react";
import { api } from "../ipc";
import type { Memo } from "../model";

/** 메모에 저장된 이미지(../images/…) 주소들. 중첩 블록 안까지 찾는다. */
export function storedImages(blocks: Memo["blocks"]) {
  const found = new Set<string>();
  const walk = (bs: Memo["blocks"]) => {
    for (const b of bs) {
      const u = b.props?.url;
      if (b.type === "image" && u?.startsWith("../images/")) found.add(u);
      if (b.children) walk(b.children);
    }
  };
  walk(blocks);
  return found;
}

/** 편집기가 받아 간 blob: 주소. 편집이 끝나면 놓아 주고, 그 뒤에 늦게 온 것도 바로 놓아 준다(#18). */
export function createBlobs() {
  const held: string[] = [];
  let closed = false;
  return {
    keep(src: string) {
      if (!closed) return held.push(src), src;
      URL.revokeObjectURL(src);
      return "";
    },
    release() {
      closed = true;
      for (const src of held.splice(0)) URL.revokeObjectURL(src);
    },
  };
}

/**
 * 저장된 이미지 주소 → blob: 주소. 이미지는 한 번만 받아 오고,
 * 블록에서 빠지거나 화면에서 사라지면 blob을 놓아 준다(하루 종일 떠 있어도 메모리가 쌓이지 않게).
 */
export function useImages(id: string, blocks: Memo["blocks"] | undefined, day?: string) {
  const [images, setImages] = useState<Record<string, string>>({});
  const owned = useRef(new Map<string, string>());
  useEffect(() => {
    if (!blocks) return;
    let live = true;
    const want = storedImages(blocks);
    let dropped = false;
    for (const [u, src] of owned.current)
      if (!want.has(u)) {
        URL.revokeObjectURL(src);
        owned.current.delete(u);
        dropped = true;
      }
    if (dropped) setImages(Object.fromEntries(owned.current));
    for (const u of want) {
      if (owned.current.has(u)) continue;
      api.image(id, u, day).then(
        (src) => {
          if (!live || owned.current.has(u)) return URL.revokeObjectURL(src);
          owned.current.set(u, src);
          setImages(Object.fromEntries(owned.current));
        },
        () => {},
      );
    }
    return () => {
      live = false;
    };
  }, [id, blocks, day]);
  useEffect(
    () => () => {
      for (const src of owned.current.values()) URL.revokeObjectURL(src);
      owned.current.clear();
    },
    [],
  );
  return images;
}
