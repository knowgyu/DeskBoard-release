export function pasteKind(text: string, image = false) {
  if (image) return "image";
  return /^https?:\/\/\S+$/i.test(text.trim()) && URL.canParse(text.trim())
    ? "link"
    : "text";
}
