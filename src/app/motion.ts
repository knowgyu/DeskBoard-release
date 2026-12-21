// 패널 전환 길이. 동작 줄이기에서는 토큰이 0ms라 바로 바뀐다(#12).
/** CSS 시간 값을 ms로. 빌드한 CSS는 200ms를 .2s로 줄여 쓰므로 단위를 본다. */
export function ms(v: string) {
  const t = v.trim();
  const n = parseFloat(t) || 0;
  return t.endsWith("ms") ? n : n * 1000;
}
export function duration(token: "--dur-fast" | "--dur-base" = "--dur-base") {
  return ms(getComputedStyle(document.documentElement).getPropertyValue(token));
}
