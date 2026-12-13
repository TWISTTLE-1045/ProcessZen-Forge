const { invoke } = window.__TAURI__.core;
const { getCurrentWindow } = window.__TAURI__.window;
const { open } = window.__TAURI__.dialog;

const appWindow = getCurrentWindow();

let state = {
  stats: { cpu_percent: 0, used_ram_gb: 0, total_ram_gb: 0, logical_cores: 8 },
  processes: [],
  service_online: false,
  config: { enforce_enabled: true, rules: [] },
  activeTab: "processes",
  affinityTarget: null,
  realtimeTarget: null,
};

const PRIORITIES = ["Realtime", "High", "AboveNormal", "Normal", "BelowNormal", "Idle"];

// Elements
const txtCpuUsage = document.getElementById("txtCpuUsage");
const txtRamUsage = document.getElementById("txtRamUsage");
const txtTotalProcesses = document.getElementById("txtTotalProcesses");
const txtSearch = document.getElementById("txtSearch");
const btnClearSearch = document.getElementById("btnClearSearch");
const chkHideProtected = document.getElementById("chkHideProtected");
const hideProtectedWrap = document.getElementById("hideProtectedWrap");
const procTableBody = document.getElementById("procTableBody");
const rulesTableBody = document.getElementById("rulesTableBody");
const processesView = document.getElementById("processesView");
const rulesView = document.getElementById("rulesView");
const navProcesses = document.getElementById("navProcesses");
const navRules = document.getElementById("navRules");
const rulesBadge = document.getElementById("rulesBadge");
const btnServiceStatus = document.getElementById("btnServiceStatus");
const txtServiceTitle = document.getElementById("txtServiceTitle");
const txtServiceSub = document.getElementById("txtServiceSub");
const toastBanner = document.getElementById("toastBanner");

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
  txtCpuUsage.textContent = `${state.stats.cpu_percent.toFixed(2)} %`;
  txtRamUsage.textContent = `${state.stats.used_ram_gb.toFixed(2)} GB`;
  txtTotalProcesses.textContent = `${state.processes.length}`;

  const count = state.config.rules.length;
  rulesBadge.textContent = count;
  rulesBadge.classList.toggle("hidden", count === 0);

  navProcesses.classList.toggle("active", state.activeTab === "processes");
  navRules.classList.toggle("active", state.activeTab === "rules");

  btnServiceStatus.className = "service-card " + (
    !state.service_online ? "offline" : state.config.enforce_enabled ? "online" : "paused"
  );
  txtServiceTitle.textContent = !state.service_online
    ? "Service Offline"
    : state.config.enforce_enabled
      ? "Auto-Enforce ON"
      : "Enforce Paused";
  txtServiceSub.textContent = !state.service_online
    ? "Start service to persist"
    : "Click to toggle";

  if (state.activeTab === "processes") {
    processesView.classList.remove("hidden");
    rulesView.classList.add("hidden");
    hideProtectedWrap.classList.remove("hidden");
    renderProcesses();
  } else {
    processesView.classList.add("hidden");
    rulesView.classList.remove("hidden");
    hideProtectedWrap.classList.add("hidden");
    renderRules();
  }
}

function renderProcesses() {
  const q = txtSearch.value.trim().toLowerCase();
  const hideProt = chkHideProtected.checked;

  const filtered = state.processes.filter((p) => {
    if (hideProt && p.is_protected) return false;
    if (!q) return true;
    return p.name.toLowerCase().includes(q) || String(p.pid).includes(q);
  });

  const frag = document.createDocumentFragment();
  for (const proc of filtered) {
    const tr = document.createElement("tr");

    const tdName = document.createElement("td");
    tdName.textContent = proc.name;
    if (proc.is_protected) {
      const badge = document.createElement("span");
      badge.className = "os-badge";
      badge.textContent = "OS";
      tdName.appendChild(badge);
    }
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
        if (chosen === "Realtime") {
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
document.getElementById("btnMaximize").addEventListener("click", (e) => {
  e.currentTarget.blur();
  appWindow.toggleMaximize();
});
document.getElementById("btnClose").addEventListener("click", () => appWindow.close());

// Navigation & Toolbar
navProcesses.addEventListener("click", () => {
  state.activeTab = "processes";
  renderAll();
});
navRules.addEventListener("click", () => {
  state.activeTab = "rules";
  renderAll();
});
document.getElementById("btnRefresh").addEventListener("click", () => refreshAll());
chkHideProtected.addEventListener("change", renderProcesses);

txtSearch.addEventListener("input", () => {
  btnClearSearch.classList.toggle("hidden", txtSearch.value.length === 0);
  renderProcesses();
});
btnClearSearch.addEventListener("click", () => {
  txtSearch.value = "";
  btnClearSearch.classList.add("hidden");
  renderProcesses();
});

document.getElementById("btnAddRule").addEventListener("click", async () => {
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
});

btnServiceStatus.addEventListener("click", async () => {
  if (!state.service_online) return;
  const res = await invoke("set_enforce_enabled", { enabled: !state.config.enforce_enabled });
  setBanner(res.message, !res.ok);
  await refreshAll();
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

// Initial load & 2s background refresh
refreshAll();
setInterval(() => {
  const active = document.activeElement;
  if (active && active.tagName === "SELECT") return;
  if (state.activeTab === "processes" && affinityOverlay.classList.contains("hidden")) {
    refreshAll();
  }
}, 2000);
