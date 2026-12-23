import { expect, test } from "vitest";

// 아래층은 위층을 모른다. 새 폴더를 만들면 여기에 층을 적는다.
const LAYERS: [RegExp, number][] = [
  [/^(model|dates|signals)\.ts$/, 0],
  [/^(ipc\.ts|board\/)/, 1],
  [/^(memo|editor)\//, 2],
  [/^desk\//, 3],
  [/^app\//, 4],
];
const layer = (f: string) => LAYERS.find(([re]) => re.test(f))?.[1];
const files = import.meta.glob("./**/*.{ts,tsx}", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
const sources = Object.entries(files)
  .map(([f, text]) => [f.slice(2), text] as const)
  .filter(([f]) => !f.includes(".test."));
/** 파일이 가져오는 src 안의 파일들. */
function imports([file, text]: readonly [string, string]) {
  return [...text.matchAll(/(?:from|import)\s*\(?\s*"(\.[^"]+)"/g)]
    .map(([, to]) => new URL(to, "x:/src/" + file).pathname.replace(/^\/?src\//, ""))
    .flatMap((to) => sources.map(([f]) => f).filter((f) => f.replace(/\.tsx?$/, "") === to));
}

test("모든 파일에 층이 있다", () => {
  expect(sources.length).toBeGreaterThan(30);
  expect(sources.map(([f]) => f).filter((f) => layer(f) === undefined)).toEqual([]);
});
test("아래층은 위층을 가져오지 않는다", () => {
  const found = sources.map((s) => imports(s).length).reduce((a, b) => a + b, 0);
  expect(found).toBeGreaterThan(60);
  const wrong = sources.flatMap((s) => imports(s).filter((to) => layer(to)! > layer(s[0])!).map((to) => s[0] + " → " + to));
  expect(wrong).toEqual([]);
});
test("Rust 명령은 ipc.ts만 부른다", () => {
  const wrong = sources.filter(([f, text]) => f !== "ipc.ts" && text.includes("@tauri-apps/api"));
  expect(wrong.map(([f]) => f)).toEqual([]);
});
