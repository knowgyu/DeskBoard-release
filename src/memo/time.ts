export function times(text: string) {
  const out = new Set<number>();
  for (const match of text.matchAll(
    /(?<!\d)(?:(오전|오후)\s*)?(\d{1,2})(?::(\d{2})(?!\d)|시(?!간)(?:\s*(?:(\d{1,2})분|(반)))?)/g,
  )) {
    let h = Number(match[2]);
    const min = Number(match[3] ?? match[4] ?? (match[5] ? 30 : 0));
    if (match[1]) {
      if (h < 1 || h > 12) continue;
      h = (h % 12) + (match[1] === "오후" ? 12 : 0);
    }
    if (h < 24 && min < 60) out.add(h * 60 + min);
  }
  return [...out];
}
