import { api, type Prefs } from "../ipc";
const system = matchMedia("(prefers-color-scheme:dark)");
let mode = "system";
function update() {
  const theme = mode === "system" ? (system.matches ? "dark" : "light") : mode;
  document.documentElement.dataset.theme = theme;
  if (location.pathname === "/" || location.pathname.endsWith("/index.html"))
    void api.tray(theme);
}
function apply(p: Prefs) {
  mode = p.theme;
  update();
}
system.onchange = update;
document.documentElement.dataset.theme = system.matches ? "dark" : "light";
void api.prefs().then(apply);
void api.on<Prefs>("preferences", apply);
