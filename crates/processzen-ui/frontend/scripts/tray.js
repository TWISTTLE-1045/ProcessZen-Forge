const { invoke } = window.__TAURI__.core;
const mq = window.matchMedia ? window.matchMedia("(prefers-color-scheme: light)") : null;

function syncTheme() {
  let pref = "dark";
  try {
    pref = localStorage.getItem("pz_theme_mode") || "dark";
  } catch (_) {}
  const eff =
    pref === "light"
      ? "light"
      : pref === "dark"
        ? "dark"
        : mq && mq.matches
          ? "light"
          : "dark";
  document.documentElement.dataset.theme = eff;
}

syncTheme();
window.addEventListener("focus", syncTheme);
window.addEventListener("storage", syncTheme);
if (mq && mq.addEventListener) mq.addEventListener("change", syncTheme);

document.getElementById("btnTrayOpen").addEventListener("click", () => invoke("tray_open_app"));
document.getElementById("btnTraySettings").addEventListener("click", () => invoke("tray_open_settings"));
document.getElementById("btnTrayExit").addEventListener("click", () => invoke("tray_exit_app"));

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") invoke("tray_hide_menu");
});
