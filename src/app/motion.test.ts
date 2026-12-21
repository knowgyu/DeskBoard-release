import { expect, test } from "vitest";
import { ms } from "./motion";
test("NFR motion token read in ms whatever the unit", () => {
  for (const [v, n] of [["200ms", 200], [" .2s", 200], ["0ms", 0], ["0s", 0], ["", 0]] as const) expect(ms(v)).toBe(n);
});
