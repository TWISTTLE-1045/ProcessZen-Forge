const { invoke } = window.__TAURI__.core;
const { getCurrentWindow } = window.__TAURI__.window;
const { open } = window.__TAURI__.dialog;

const appWindow = getCurrentWindow();

let state = {
  stats: { cpu_percent: 0, used_ram_gb: 0, total_ram_gb: 0, logical_cores: 8 },
  processes: [],
  service_online: false,
  config: { enforce_enabled: true, rules: [] },
  activeTab: "dashboard",
  hideOsProtected: true,
  realtimeWarn: true,
  affinityTarget: null,
  realtimeTarget: null,
};

const PRIORITIES = ["Realtime", "High", "AboveNormal", "Normal", "BelowNormal", "Idle"];

// Views & Nav
const views = {
  dashboard: document.getElementById("viewDashboard"),
  processes: document.getElementById("viewProcesses"),
  rules: document.getElementById("viewRules"),
  settings: document.getElementById("viewSettings"),
};

const navs = {
  dashboard: document.getElementById("navDashboard"),
  processes: document.getElementById("navProcesses"),
  rules: document.getElementById("navRules"),
  settings: document.getElementById("navSettings"),
};

// Elements
const btnTopStatus = document.getElementById("btnTopStatus");
const txtTopStatus = document.getElementById("txtTopStatus");
const shieldBadge = document.getElementById("shieldBadge");
const heroTitle = document.getElementById("heroTitle");
const heroSub = document.getElementById("heroSub");
const tileRulesLabel = document.getElementById("tileRulesLabel");
const tileEnforceLabel = document.getElementById("tileEnforceLabel");
const txtSearch = document.getElementById("txtSearch");
const btnClearSearch = document.getElementById("btnClearSearch");
const procTableBody = document.getElementById("procTableBody");
const rulesTableBody = document.getElementById("rulesTableBody");
const swAutoEnforce = document.getElementById("swAutoEnforce");
const swHideOs = document.getElementById("swHideOs");
const swRealtimeWarn = document.getElementById("swRealtimeWarn");
const txtAboutSvc = document.getElementById("txtAboutSvc");

// Modals
const affinityOverlay = document.getElementById("affinityOverlay");
const affinityTargetName = document.getElementById("affinityTargetName");
const coresGrid = document.getElementById("coresGrid");
const txtCoreSummary = document.getElementById("txtCoreSummary");
const realtimeOverlay = document.getElementById("realtimeOverlay");
const realtimeMsg = document.getElementById("realtimeMsg");

let toastTimer = null;
function setBanner(msg, isError = false) {
  toastBanner.textContent = msg;
  toastBanner.className = isError ? "toast error" : "toast";
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => toastBanner.classList.add("hidden"), 3200);
}

function switchTab(tab) {
  state.activeTab = tab;
  Object.keys(views).forEach((k) => {
    views[k].classList.toggle("hidden", k !== tab);
    navs[k].classList.toggle("active", k === tab);
  });
  renderAll();
}

async function refreshAll() {
  try {
    const data = await invoke("get_dashboard_state");
    state.stats = data.stats;
    state.processes = data.processes;
    state.service_online = data.service_online;
    state.config = data.config;
    renderAll();
  } catch (err) {
    setBanner(`Refresh failed: ${err}`, true);
  }
}

function renderAll() {
  const manageableCount = state.processes.filter((p) => !state.hideOsProtected || !p.is_protected).length;
  const rulesCount = state.config.rules.length;
  const statusClass = !state.service_online
    ? "offline"
    : state.config.enforce_enabled
      ? "online"
      : "paused";

  btnTopStatus.className = `top-status-pill ${statusClass}`;
  shieldBadge.className = `shield-wrap ${statusClass}`;

  txtTopStatus.textContent = !state.service_online
    ? "Service Offline"
    : state.config.enforce_enabled
      ? "Auto-Enforce ON"
      : "Enforce Paused";

  heroTitle.textContent = !state.service_online
    ? "Service is offline"
    : state.config.enforce_enabled
      ? "You are optimized"
      : "Auto-Enforce is paused";

  heroSub.textContent = `CPU: ${state.stats.cpu_percent.toFixed(1)}%  •  RAM: ${state.stats.used_ram_gb.toFixed(1)} GB  •  ${manageableCount} Apps  •  ${rulesCount} Saved Rules`;
  tileRulesLabel.textContent = `Saved Rules (${rulesCount})`;
  tileEnforceLabel.textContent = !state.service_online
    ? "Service Offline"
    : state.config.enforce_enabled
      ? "Auto-Enforce: ON"
      : "Auto-Enforce: OFF";

  swAutoEnforce.checked = state.service_online && state.config.enforce_enabled;
  swAutoEnforce.disabled = !state.service_online;
  txtAboutSvc.textContent = state.service_online ? "Service Online" : "Service Offline";

  if (state.activeTab === "processes") {
    renderProcesses();
  } else if (state.activeTab === "rules") {
    renderRules();
  }
}

function renderProcesses() {
  const q = txtSearch.value.trim().toLowerCase();
  const filtered = state.processes.filter((p) => {
    if (state.hideOsProtected && p.is_protected) return false;
    if (!q) return true;
    return p.name.toLowerCase().includes(q) || String(p.pid).includes(q);
  });

  const frag = document.createDocumentFragment();
  for (const proc of filtered) {
    const tr = document.createElement("tr");

    const tdName = document.createElement("td");
    tdName.textContent = proc.name;
    tr.appendChild(tdName);

    const tdPid = document.createElement("td");
    tdPid.textContent = proc.pid;
    tr.appendChild(tdPid);

    const tdMem = document.createElement("td");
    tdMem.textContent = `${proc.memory_mb} MB`;
    tr.appendChild(tdMem);

    const tdPrio = document.createElement("td");
    if (proc.is_protected) {
      tdPrio.textContent = proc.priority || "-";
      tdPrio.style.color = "var(--text-secondary)";
    } else {
      const sel = document.createElement("select");
      sel.className = "prio-select";
      const cur = proc.priority || "Normal";
      for (const p of PRIORITIES) {
        const opt = document.createElement("option");
        opt.value = p;
        opt.textContent = p;
        if (p.toLowerCase() === cur.toLowerCase()) opt.selected = true;
        sel.appendChild(opt);
      }
      sel.addEventListener("change", () => {
        const chosen = sel.value;
        if (chosen === "Realtime" && state.realtimeWarn) {
          sel.value = cur;
          openRealtimeModal(proc.name, proc.pid);
        } else {
          saveAndApplyRule(proc.name, null, chosen, proc.pid);
        }
      });
      tdPrio.appendChild(sel);
    }
    tr.appendChild(tdPrio);

    const tdCores = document.createElement("td");
    if (proc.is_protected) {
      tdCores.textContent = "Protected";
      tdCores.style.color = "var(--text-secondary)";
    } else {
      const btn = document.createElement("button");
      btn.className = "ghost-btn";
      btn.textContent = "⚙ Cores";
      btn.addEventListener("click", () => {
        openAffinityModal(proc.name, proc.pid, proc.affinity_mask);
      });
      tdCores.appendChild(btn);
    }
    tr.appendChild(tdCores);

    frag.appendChild(tr);
  }

  procTableBody.replaceChildren(frag);
}

function renderRules() {
  const frag = document.createDocumentFragment();
  for (const rule of state.config.rules) {
    const tr = document.createElement("tr");
    tr.innerHTML = `
      <td>${escapeHtml(rule.process_name)}</td>
      <td>${escapeHtml(rule.priority || "Unchanged")}</td>
      <td>${rule.affinity_mask ? "0x" + rule.affinity_mask.toString(16).toUpperCase() : "Unchanged"}</td>
      <td></td>
    `;
    const btn = document.createElement("button");
    btn.className = "ghost-btn";
    btn.textContent = "Remove";
    btn.addEventListener("click", async () => {
      const res = await invoke("remove_rule", { processName: rule.process_name });
      setBanner(res.message, !res.ok);
      await refreshAll();
    });
    tr.lastElementChild.appendChild(btn);
    frag.appendChild(tr);
  }
  rulesTableBody.replaceChildren(frag);
}

async function saveAndApplyRule(processName, affinityMask, priority, applyPid) {
  const res = await invoke("upsert_rule", {
    processName,
    affinityMask,
    priority,
    applyPid,
  });
  setBanner(res.message, !res.ok);
  await refreshAll();
}

async function toggleAutoEnforce() {
  if (!state.service_online) {
    setBanner("ProcessZen Service is offline.", true);
    return;
  }
  const res = await invoke("set_enforce_enabled", { enabled: !state.config.enforce_enabled });
  setBanner(res.message, !res.ok);
  await refreshAll();
}

async function pickExeAndAddRule() {
  const selected = await open({
    multiple: false,
    filters: [{ name: "Executable", extensions: ["exe"] }],
  });
  if (selected && typeof selected === "string") {
    const fileName = selected.split(/[\\/]/).pop().replace(/\.exe$/i, "");
    const existing = state.config.rules.find(
      (r) => r.process_name.toLowerCase() === fileName.toLowerCase()
    );
    openAffinityModal(fileName, null, existing ? existing.affinity_mask : null);
  }
}

function openAffinityModal(processName, pid, initialMask) {
  const coreCount = Math.min(Math.max(state.stats.logical_cores || 8, 1), 64);
  const mask = initialMask && initialMask > 0 ? BigInt(initialMask) : ~0n;
  const cores = Array.from({ length: coreCount }, (_, i) => (mask & (1n << BigInt(i))) !== 0n);

  state.affinityTarget = { processName, pid, cores };
  affinityTargetName.textContent = pid
    ? `Configure cores for ${processName} (PID ${pid})`
    : `Rule for ${processName} (Auto-Start)`;

  renderCoreTiles();
  affinityOverlay.classList.remove("hidden");
}

function renderCoreTiles() {
  const { cores } = state.affinityTarget;
  const frag = document.createDocumentFragment();
  cores.forEach((active, idx) => {
    const tile = document.createElement("div");
    tile.className = active ? "core-tile active" : "core-tile";
    tile.innerHTML = `
      <div class="core-check">✓</div>
      <div class="core-lbl">CORE</div>
      <div class="core-num">${idx}</div>
    `;
    tile.addEventListener("click", () => {
      cores[idx] = !cores[idx];
      renderCoreTiles();
    });
    frag.appendChild(tile);
  });
  coresGrid.replaceChildren(frag);
  const selected = cores.filter(Boolean).length;
  txtCoreSummary.textContent = `${selected} of ${cores.length} cores selected`;
}

function openRealtimeModal(processName, pid) {
  state.realtimeTarget = { processName, pid };
  realtimeMsg.textContent = `Setting '${processName}' to Realtime priority can starve Windows mouse/keyboard threads and freeze your PC. Use 'High' for games instead.`;
  realtimeOverlay.classList.remove("hidden");
}

function escapeHtml(str) {
  return String(str)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;");
}

// Titlebar Controls
document.getElementById("btnMinimize").addEventListener("click", (e) => {
  e.currentTarget.blur();
  appWindow.minimize();
});
document.getElementById("btnClose").addEventListener("click", () => appWindow.close());
btnTopStatus.addEventListener("click", toggleAutoEnforce);

// Sidebar Nav
navs.dashboard.addEventListener("click", () => switchTab("dashboard"));
navs.processes.addEventListener("click", () => switchTab("processes"));
navs.rules.addEventListener("click", () => switchTab("rules"));
navs.settings.addEventListener("click", () => switchTab("settings"));

// Dashboard Quick Tiles (100% real actions!)
document.getElementById("tileProcesses").addEventListener("click", () => switchTab("processes"));
document.getElementById("tileRules").addEventListener("click", () => switchTab("rules"));
document.getElementById("tileToggleEnforce").addEventListener("click", toggleAutoEnforce);
document.getElementById("tileRefresh").addEventListener("click", async () => {
  await refreshAll();
  setBanner("Stats & processes refreshed");
});
document.getElementById("tileSettings").addEventListener("click", () => switchTab("settings"));
document.getElementById("tileAddRule").addEventListener("click", pickExeAndAddRule);

// Sub-view buttons & Settings
document.getElementById("btnRefreshProc").addEventListener("click", refreshAll);
document.getElementById("btnRulesAdd").addEventListener("click", pickExeAndAddRule);

const sTabs = {
  general: [document.getElementById("stabGeneral"), document.getElementById("spaneGeneral")],
  safety: [document.getElementById("stabSafety"), document.getElementById("spaneSafety")],
  about: [document.getElementById("stabAbout"), document.getElementById("spaneAbout")],
};
Object.keys(sTabs).forEach((k) => {
  sTabs[k][0].addEventListener("click", () => {
    Object.keys(sTabs).forEach((other) => {
      sTabs[other][0].classList.toggle("active", other === k);
      sTabs[other][1].classList.toggle("hidden", other !== k);
    });
  });
});

swAutoEnforce.addEventListener("change", toggleAutoEnforce);
swHideOs.addEventListener("change", () => {
  state.hideOsProtected = swHideOs.checked;
  renderAll();
});
swRealtimeWarn.addEventListener("change", () => {
  state.realtimeWarn = swRealtimeWarn.checked;
});
document.getElementById("btnSettingsOpenRules").addEventListener("click", () => switchTab("rules"));
document.getElementById("btnAboutRefresh").addEventListener("click", async () => {
  await refreshAll();
  setBanner(state.service_online ? "Service is online" : "Service is offline", !state.service_online);
});

txtSearch.addEventListener("input", () => {
  btnClearSearch.classList.toggle("hidden", txtSearch.value.length === 0);
  renderProcesses();
});
btnClearSearch.addEventListener("click", () => {
  txtSearch.value = "";
  btnClearSearch.classList.add("hidden");
  renderProcesses();
});

// Affinity Modal Buttons
document.getElementById("btnCoresAll").addEventListener("click", () => {
  state.affinityTarget.cores.fill(true);
  renderCoreTiles();
});
document.getElementById("btnCoresEven").addEventListener("click", () => {
  state.affinityTarget.cores = state.affinityTarget.cores.map((_, i) => i % 2 === 0);
  renderCoreTiles();
});
document.getElementById("btnCoresOdd").addEventListener("click", () => {
  state.affinityTarget.cores = state.affinityTarget.cores.map((_, i) => i % 2 !== 0);
  renderCoreTiles();
});
document.getElementById("btnAffinityCancel").addEventListener("click", () => {
  affinityOverlay.classList.add("hidden");
});
document.getElementById("btnAffinityClose").addEventListener("click", () => {
  affinityOverlay.classList.add("hidden");
});
document.getElementById("btnAffinityApply").addEventListener("click", async () => {
  const { processName, pid, cores } = state.affinityTarget;
  let mask = 0n;
  cores.forEach((active, i) => {
    if (active) mask |= 1n << BigInt(i);
  });
  if (mask === 0n) {
    setBanner("Please select at least 1 CPU core.", true);
    return;
  }
  affinityOverlay.classList.add("hidden");
  await saveAndApplyRule(processName, Number(mask), null, pid);
});

// Realtime Warning Modal Buttons
document.getElementById("btnRealtimeUseHigh").addEventListener("click", async () => {
  const { processName, pid } = state.realtimeTarget;
  realtimeOverlay.classList.add("hidden");
  await saveAndApplyRule(processName, null, "High", pid);
});
document.getElementById("btnRealtimeProceed").addEventListener("click", async () => {
  const { processName, pid } = state.realtimeTarget;
  realtimeOverlay.classList.add("hidden");
  await saveAndApplyRule(processName, null, "Realtime", pid);
});
document.getElementById("btnRealtimeCancel").addEventListener("click", () => {
  realtimeOverlay.classList.add("hidden");
});

// Initialize Lucide Icons & Initial Load
if (window.lucide) {
  window.lucide.createIcons();
}
refreshAll();
setInterval(() => {
  const active = document.activeElement;
  if (active && active.tagName === "SELECT") return;
  if (affinityOverlay.classList.contains("hidden")) {
    refreshAll();
  }
}, 2000);
