const { invoke } = window.__TAURI__.core;
const { getCurrentWindow } = window.__TAURI__.window;
const { open } = window.__TAURI__.dialog;

const appWindow = getCurrentWindow();

let state = {
  stats: {
    cpu_percent: 0,
    cpu_name: "Processor",
    cpu_ghz: 0,
    used_ram_gb: 0,
    total_ram_gb: 0,
    logical_cores: 8,
    uptime_secs: 0,
    disks: [],
    networks: [],
    gpus: [],
  },
  processes: [],
  service_online: false,
  config: { enforce_enabled: true, rules: [] },
  activeTab: "dashboard",
  dashMetric: "cpu",
  perfHistory: new Map(),
  procPage: 1,
  rulesPage: 1,
  procPageSize: 16,
  searchQuery: "",
  realtimeWarn: true,
  affinityTarget: null,
  realtimeTarget: null,
  iconCache: new Map(),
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
const dashSidebarCards = document.getElementById("dashSidebarCards");
const dashScrollbar = document.getElementById("dashScrollbar");
const dashScrollThumb = document.getElementById("dashScrollThumb");
const dashMetricTitle = document.getElementById("dashMetricTitle");
const dashHardwareName = document.getElementById("dashHardwareName");
const dashAxisLeft = document.getElementById("dashAxisLeft");
const dashAxisRight = document.getElementById("dashAxisRight");
const dashKpiGrid = document.getElementById("dashKpiGrid");
const dashSpecList = document.getElementById("dashSpecList");
const mainPerfChart = document.getElementById("mainPerfChart");
const txtSearch = document.getElementById("txtSearch");
const btnTopSearch = document.getElementById("btnTopSearch");
const procTableBody = document.getElementById("procTableBody");
const rulesTableBody = document.getElementById("rulesTableBody");
const swAutoEnforce = document.getElementById("swAutoEnforce");
const swSystemTray = document.getElementById("swSystemTray");
const swRealtimeWarn = document.getElementById("swRealtimeWarn");
const txtAboutSvc = document.getElementById("txtAboutSvc");

const PRIORITY_LABELS = {
  Realtime: "Real Time",
  High: "High",
  AboveNormal: "Above Normal",
  Normal: "Normal",
  BelowNormal: "Below Normal",
  Idle: "Low",
};

// Modals
const affinityOverlay = document.getElementById("affinityOverlay");
const affinityTargetName = document.getElementById("affinityTargetName");
const prioDropdown = document.getElementById("prioDropdown");
const prioDropdownBtn = document.getElementById("prioDropdownBtn");
const prioDropdownLabel = document.getElementById("prioDropdownLabel");
const prioDropdownMenu = document.getElementById("prioDropdownMenu");
const coresSection = document.getElementById("coresSection");
const coresGrid = document.getElementById("coresGrid");
const presetIndicator = document.getElementById("presetIndicator");
const coresScrollbar = document.getElementById("coresScrollbar");
const coresScrollThumb = document.getElementById("coresScrollThumb");
const btnCoresAll = document.getElementById("btnCoresAll");
const btnCoresEven = document.getElementById("btnCoresEven");
const btnCoresOdd = document.getElementById("btnCoresOdd");
const realtimeOverlay = document.getElementById("realtimeOverlay");
const realtimeMsg = document.getElementById("realtimeMsg");
const btnRealtimeDetails = document.getElementById("btnRealtimeDetails");
const deleteRuleOverlay = document.getElementById("deleteRuleOverlay");
const deleteRuleMsg = document.getElementById("deleteRuleMsg");
const btnDeleteRuleDetails = document.getElementById("btnDeleteRuleDetails");
let pendingDeleteRuleName = null;

function syncMsgboxDetails(descEl, btnEl) {
  if (!descEl || !btnEl) return;
  descEl.classList.remove("expanded");
  btnEl.classList.remove("expanded");
  const label = btnEl.querySelector("span");
  if (label) label.textContent = "Show details";
  btnEl.classList.add("hidden");
  requestAnimationFrame(() => {
    const isOverflowing = descEl.scrollHeight > descEl.clientHeight + 2;
    btnEl.classList.toggle("hidden", !isOverflowing);
  });
}

function bindMsgboxDetailsToggle(descEl, btnEl) {
  if (!descEl || !btnEl) return;
  btnEl.addEventListener("click", () => {
    const expanded = descEl.classList.toggle("expanded");
    btnEl.classList.toggle("expanded", expanded);
    const label = btnEl.querySelector("span");
    if (label) label.textContent = expanded ? "Hide details" : "Show details";
  });
}
bindMsgboxDetailsToggle(realtimeMsg, btnRealtimeDetails);
bindMsgboxDetailsToggle(deleteRuleMsg, btnDeleteRuleDetails);

let toastTimer = null;
function setBanner(msg, isError = false) {
  toastBanner.innerHTML = "";
  const icon = document.createElement("span");
  icon.className = "toast-icon";
  icon.innerHTML = isError
    ? `<svg viewBox="0 0 16 16" fill="none"><path fill="#eab308" d="M5.82 2.275c.956-1.7 3.404-1.7 4.36 0l4.496 8.004c.936 1.667-.269 3.725-2.18 3.725H3.503c-1.911 0-3.115-2.058-2.179-3.725zm3.488.49a1.5 1.5 0 0 0-2.616 0L2.195 10.77a1.5 1.5 0 0 0 1.308 2.234h8.993a1.5 1.5 0 0 0 1.308-2.234zM8 9.5A.75.75 0 1 1 8 11a.75.75 0 0 1 0-1.5M8 5a.5.5 0 0 1 .5.5V8a.5.5 0 0 1-1 0V5.5A.5.5 0 0 1 8 5"/></svg>`
    : `<svg viewBox="0 0 48 48" fill="none"><path fill="#0035ba" fill-rule="evenodd" d="M24 10a2 2 0 0 1 2 2v18a2 2 0 1 1-4 0V12a2 2 0 0 1 2-2m0 28a2 2 0 1 0 0-4a2 2 0 0 0 0 4" clip-rule="evenodd"/></svg>`;
  const text = document.createElement("span");
  text.className = "toast-msg";
  text.textContent = msg;
  toastBanner.appendChild(icon);
  toastBanner.appendChild(text);
  toastBanner.className = isError ? "toast error" : "toast";
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => toastBanner.classList.add("hidden"), 3200);
}

const navIndicator = document.getElementById("navIndicator");
const topbarTitle = document.getElementById("topbarTitle");
const procTopbarTools = document.getElementById("procTopbarTools");
const btnDashAddRule = document.getElementById("btnDashAddRule");
const procPagination = document.getElementById("procPagination");
const procTableWrap = document.getElementById("procTableWrap");
const procScrollbar = document.getElementById("procScrollbar");
const procScrollThumb = document.getElementById("procScrollThumb");
const rulesPagination = document.getElementById("rulesPagination");
const rulesTableWrap = document.getElementById("rulesTableWrap");
const rulesScrollbar = document.getElementById("rulesScrollbar");
const rulesScrollThumb = document.getElementById("rulesScrollThumb");
const TAB_TITLES = {
  dashboard: "Dashboard",
  processes: "Process",
  rules: "Saved Rules",
  settings: "Settings",
};

function moveNavIndicator(tab) {
  const btn = navs[tab];
  if (!btn || !navIndicator) return;
  const offsetY = btn.offsetTop - (navIndicator.offsetHeight - btn.offsetHeight) / 2;
  navIndicator.style.transform = `translateY(${offsetY}px)`;
}

function syncTopbarControls() {
  const tab = state.activeTab;
  const isProc = tab === "processes";
  const isRules = tab === "rules";
  const hasRules = (state.config?.rules || []).length > 0;
  const showSearchRefresh = isProc || (isRules && hasRules);
  const showAddRule = !isProc;
  if (procTopbarTools) {
    procTopbarTools.classList.remove("hidden");
    procTopbarTools.classList.toggle("collapsed", !showSearchRefresh);
  }
  if (btnDashAddRule) {
    const iconOnly = isRules && hasRules;
    btnDashAddRule.classList.toggle("hidden", !showAddRule);
    btnDashAddRule.classList.toggle("icon-only", iconOnly);
    if (iconOnly) {
      btnDashAddRule.dataset.tooltip = "Add rule from an .exe file";
      btnDashAddRule.dataset.tooltipPos = "bottom";
    } else {
      delete btnDashAddRule.dataset.tooltip;
      delete btnDashAddRule.dataset.tooltipPos;
    }
  }
}

function switchTab(tab) {
  state.activeTab = tab;
  if (tab === "settings" && typeof openSettingsPage === "function") {
    openSettingsPage("root");
  }
  if (topbarTitle) {
    topbarTitle.textContent = TAB_TITLES[tab] || "Dashboard";
  }
  Object.keys(navs).forEach((k) => {
    navs[k].classList.toggle("active", k === tab);
  });
  moveNavIndicator(tab);
  syncTopbarControls();

  requestAnimationFrame(() => {
    if (state.activeTab !== tab) return;
    Object.keys(views).forEach((k) => {
      views[k].classList.toggle("hidden", k !== tab);
    });
    renderAll();
    if (tab === "processes" || tab === "rules") {
      setTimeout(() => {
        if (state.activeTab === tab) refreshAll(true);
      }, 240);
    }
  });
}

async function prewarmProcessesOnce() {
  if (state.processes.length > 0) return;
  try {
    const data = await invoke("get_dashboard_state", { includeProcesses: true });
    if (data && Array.isArray(data.processes)) {
      state.processes = data.processes;
      const topPaths = new Set(["__default__"]);
      for (const p of state.processes.filter(isProcessManageable).slice(0, state.procPageSize)) {
        if (p.exe_path) topPaths.add(p.exe_path);
      }
      await loadMissingProcessIcons(Array.from(topPaths));
      renderProcesses();
    }
  } catch (_) {}
}

async function refreshAll(forceProcs = false) {
  try {
    const needProcs = forceProcs || state.activeTab === "processes" || state.activeTab === "rules";
    const data = await invoke("get_dashboard_state", { includeProcesses: needProcs });
    state.stats = data.stats;
    if (needProcs) {
      state.processes = data.processes;
    }
    state.service_online = data.service_online;
    state.config = data.config;
    pushPerfSample();
    renderAll();
  } catch (err) {
    setBanner(`Refresh failed: ${err}`, true);
  }
}

const PERF_COLORS = {
  cpu: { stroke: "#0ea5e9", fill: "rgba(14, 165, 233, 0.24)" },
  memory: { stroke: "#2563eb", fill: "rgba(37, 99, 235, 0.28)" },
  disk: { stroke: "#22c55e", fill: "rgba(34, 197, 94, 0.24)" },
  net: { stroke: "#f59e0b", fill: "rgba(245, 158, 11, 0.24)" },
  gpu: { stroke: "#a855f7", fill: "rgba(168, 85, 247, 0.24)" },
};

function formatNetRate(mbps) {
  if (mbps >= 1.0) return `${mbps.toFixed(1)} Mbps`;
  const kbps = mbps * 1000;
  if (kbps < 0.05) return "0 Kbps";
  return `${kbps.toFixed(1)} Kbps`;
}

function formatNetRateShort(mbps) {
  if (mbps >= 1.0) return `${mbps.toFixed(1)} Mbps`;
  const kbps = mbps * 1000;
  if (kbps < 0.05) return "0";
  return `${Math.round(kbps)} Kbps`;
}

function formatUptime(secs) {
  const s = Math.max(0, Math.floor(secs || 0));
  const days = Math.floor(s / 86400);
  const hrs = Math.floor((s % 86400) / 3600);
  const mins = Math.floor((s % 3600) / 60);
  const rem = s % 60;
  const pad = (n) => String(n).padStart(2, "0");
  return `${days}:${pad(hrs)}:${pad(mins)}:${pad(rem)}`;
}

function formatDiskSpeed(kbps) {
  if (kbps >= 1024) return `${(kbps / 1024).toFixed(1)} MB/s`;
  return `${Math.round(kbps)} KB/s`;
}

function formatVram(gb) {
  if (gb > 0 && gb < 1.0) return `${Math.round(gb * 1024)} MB`;
  return `${gb.toFixed(1)} GB`;
}

function getHardwareDevices() {
  const s = state.stats;
  const cpuPct = Math.min(100, Math.max(0, s.cpu_percent || 0));
  const baseGhz = s.cpu_ghz || 0;
  const liveGhz = s.cpu_current_ghz || baseGhz;
  const usedRam = s.used_ram_gb || 0;
  const totalRam = s.total_ram_gb || 0;
  const availRam = Math.max(0, totalRam - usedRam);
  const ramPct = totalRam > 0 ? Math.min(100, Math.max(0, (usedRam / totalRam) * 100)) : 0;
  const commitUsed = s.commit_used_gb || 0;
  const commitLimit = s.commit_limit_gb || 0;
  const totalProcs = s.processes_count || (state.processes || []).length;
  const threadsCount = s.threads_count || 0;
  const handlesCount = s.handles_count || 0;
  const uptimeStr = formatUptime(s.uptime_secs);
  const cpuTempText = s.cpu_temp_c != null ? `${s.cpu_temp_c} °C` : "—";

  const list = [
    {
      id: "cpu",
      kind: "cpu",
      title: "CPU",
      sub1: `${Math.round(cpuPct)}%  ${liveGhz.toFixed(2)} GHz`,
      sub2: "",
      hardwareName: s.cpu_name || "Processor",
      axisLeft: "% Utilization",
      axisRight: "100%",
      kpis: [
        ["Utilization", `${Math.round(cpuPct)}%`],
        ["Speed", `${liveGhz.toFixed(2)} GHz`],
        ["Processes", `${totalProcs}`],
        ["Threads", `${threadsCount}`],
        ["Handles", `${handlesCount}`],
        ["Temperature", cpuTempText],
        ["Up time", uptimeStr],
      ],
      specs: [
        ["Base speed", `${baseGhz.toFixed(2)} GHz`],
        ["Sockets", `${s.sockets || 1}`],
        ["Cores", `${s.physical_cores || 1}`],
        ["Logical processors", `${s.logical_cores || 0}`],
        ["Virtualization", s.virtualization_enabled ? "Enabled" : "Disabled"],
        ["L1 cache", `${s.l1_cache_kb || 0} KB`],
        ["L2 cache", `${(s.l2_cache_mb || 0).toFixed(1)} MB`],
        ["L3 cache", `${(s.l3_cache_mb || 0).toFixed(1)} MB`],
      ],
      value: cpuPct,
    },
    {
      id: "memory",
      kind: "memory",
      title: "Memory",
      sub1: `${usedRam.toFixed(1)}/${totalRam.toFixed(1)} GB (${Math.round(ramPct)}%)`,
      sub2: "",
      hardwareName: `${(s.mem_installed_gb || totalRam).toFixed(1)} GB${s.mem_type ? " " + s.mem_type : ""}`,
      axisLeft: "Memory usage",
      axisRight: `${totalRam.toFixed(1)} GB`,
      kpis: [
        ["In use", `${usedRam.toFixed(1)} GB`],
        ["Available", `${availRam.toFixed(1)} GB`],
        ["Committed", `${commitUsed.toFixed(1)}/${commitLimit.toFixed(1)} GB`],
        ["Cached", `${(s.mem_cached_gb || 0).toFixed(1)} GB`],
        ["Paged pool", `${Math.round(s.mem_paged_pool_mb || 0)} MB`],
        ["Non-paged pool", `${(s.mem_nonpaged_pool_mb || 0) >= 1024 ? ((s.mem_nonpaged_pool_mb || 0) / 1024).toFixed(1) + " GB" : Math.round(s.mem_nonpaged_pool_mb || 0) + " MB"}`],
      ],
      specs: [
        ["Speed", s.mem_speed_mts ? `${s.mem_speed_mts} MT/s` : "—"],
        ["Slots used", s.mem_slots_total ? `${s.mem_slots_used} of ${s.mem_slots_total}` : "—"],
        ["Form factor", s.mem_form_factor || "—"],
        ["Hardware reserved", `${s.mem_hw_reserved_mb || 0} MB`],
      ],
      value: ramPct,
    },
  ];

  for (const d of s.disks || []) {
    const pct = Math.min(100, Math.max(0, d.active_percent || 0));
    list.push({
      id: d.id,
      kind: "disk",
      title: d.title,
      sub1: d.disk_type || "SSD",
      sub2: `${Math.round(pct)}%`,
      hardwareName: d.model || d.label,
      axisLeft: "Active time",
      axisRight: "100%",
      kpis: [
        ["Active time", `${Math.round(pct)}%`],
        ["Avg response time", `${Math.round(d.avg_response_ms || 0)} ms`],
        ["Read speed", formatDiskSpeed(d.read_kbps || 0)],
        ["Write speed", formatDiskSpeed(d.write_kbps || 0)],
      ],
      specs: [
        ["Capacity", `${d.total_gb.toFixed(0)} GB`],
        ["Formatted", `${d.total_gb.toFixed(0)} GB`],
        ["System disk", d.is_system_disk ? "Yes" : "No"],
        ["Page file", d.has_page_file ? "Yes" : "No"],
        ["Type", d.disk_type || "SSD"],
      ],
      value: pct,
    });
  }

  for (const n of s.networks || []) {
    const pct = Math.min(100, Math.max(0, n.utilization_percent || 0));
    const linkStr =
      n.link_mbps >= 1000
        ? `${(n.link_mbps / 1000).toFixed(1)} Gbps`
        : `${Math.round(n.link_mbps)} Mbps`;
    const sShort = n.send_mbps >= 1.0 ? `${n.send_mbps.toFixed(1)}M` : `${Math.round(n.send_mbps * 1000)}`;
    const rShort = formatNetRate(n.recv_mbps);
    list.push({
      id: n.id,
      kind: "net",
      title: n.title,
      sub1: n.conn_type || n.title,
      sub2: `S: ${sShort} R: ${rShort}`,
      hardwareName: n.adapter_name || n.title,
      axisLeft: "Throughput",
      axisRight: linkStr,
      kpis: [
        ["Send", formatNetRate(n.send_mbps)],
        ["Receive", formatNetRate(n.recv_mbps)],
      ],
      specs: [
        ["Adapter name", n.title],
        ["Connection type", n.conn_type || n.title],
        ["IPv4 address", n.ipv4 || "—"],
        ["IPv6 address", n.ipv6 || "—"],
      ],
      value: Math.max(pct, Math.min(100, (n.send_mbps + n.recv_mbps) * 2)),
    });
  }

  for (const g of s.gpus || []) {
    const pct = Math.min(100, Math.max(0, g.utilization_percent || 0));
    const dedTotal = g.vram_gb || 0;
    const dedUsed = g.dedicated_used_gb || 0;
    const sharedTotal = g.shared_vram_gb || 0;
    const sharedUsed = g.shared_used_gb || 0;
    const fmtPair = (u, t) =>
      t < 1 ? `${Math.round(u * 1024)}/${Math.round(t * 1024)} MB` : `${u.toFixed(1)}/${t.toFixed(1)} GB`;
    const dedPair = fmtPair(dedUsed, dedTotal);
    const sharedPair = fmtPair(sharedUsed, sharedTotal);
    const totalPair = fmtPair(dedUsed + sharedUsed, dedTotal + sharedTotal);
    const dedStr = formatVram(dedTotal);
    const tempText = g.temp_c != null ? `${g.temp_c} °C` : null;
    list.push({
      id: g.id,
      kind: "gpu",
      title: g.title,
      sub1: g.name,
      sub2: tempText ? `${Math.round(pct)}% (${tempText})` : `${Math.round(pct)}% • ${dedStr}`,
      hardwareName: g.name,
      axisLeft: "3D Utilization",
      axisRight: "100%",
      kpis: [
        ["Utilization", `${Math.round(pct)}%`],
        ["Dedicated GPU mem", dedPair],
        ["GPU Memory", totalPair],
        ["Shared GPU mem", sharedPair],
        ...(tempText ? [["Temperature", tempText]] : []),
      ],
      specs: [
        ["Driver version", g.driver_version || "—"],
        ["Driver date", g.driver_date || "—"],
        ["DirectX version", g.directx_version || "—"],
        ["Physical location", g.physical_location || "—"],
      ],
      value: pct,
    });
  }

  return list;
}

function pushPerfSample() {
  for (const dev of getHardwareDevices()) {
    let arr = state.perfHistory.get(dev.id);
    if (!arr) {
      arr = Array(21).fill(0);
      state.perfHistory.set(dev.id, arr);
    }
    arr.push(dev.value);
    if (arr.length > 21) arr.shift();
  }
}

function drawPerfChart(canvas, values, strokeColor, fillColor, showGrid) {
  if (!canvas) return;
  const rect = canvas.getBoundingClientRect();
  if (rect.width <= 0 || rect.height <= 0) return;

  const dpr = window.devicePixelRatio || 1;
  const w = Math.round(rect.width * dpr);
  const h = Math.round(rect.height * dpr);
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }

  const ctx = canvas.getContext("2d");
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  const cw = rect.width;
  const ch = rect.height;
  ctx.clearRect(0, 0, cw, ch);

  if (showGrid) {
    ctx.strokeStyle = document.documentElement.dataset.theme === "light" ? "rgba(0, 0, 0, 0.08)" : "#1e2230";
    ctx.lineWidth = 1;
    const cols = 10;
    const rows = 4;
    for (let i = 1; i < cols; i++) {
      const x = Math.round((cw / cols) * i) + 0.5;
      ctx.beginPath();
      ctx.moveTo(x, 0);
      ctx.lineTo(x, ch);
      ctx.stroke();
    }
    for (let j = 1; j < rows; j++) {
      const y = Math.round((ch / rows) * j) + 0.5;
      ctx.beginPath();
      ctx.moveTo(0, y);
      ctx.lineTo(cw, y);
      ctx.stroke();
    }
  }

  if (!values || values.length < 2) return;
  const stepX = cw / (values.length - 1);
  const padBottom = 1;
  const usableH = ch - 4;

  ctx.beginPath();
  values.forEach((v, idx) => {
    const x = idx * stepX;
    const y = ch - padBottom - (Math.min(100, Math.max(0, v)) / 100) * usableH;
    if (idx === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  });

  ctx.strokeStyle = strokeColor;
  ctx.lineWidth = showGrid ? 1.6 : 1.3;
  ctx.lineJoin = "round";
  ctx.stroke();

  ctx.lineTo(cw, ch);
  ctx.lineTo(0, ch);
  ctx.closePath();
  ctx.fillStyle = fillColor;
  ctx.fill();
}

function renderDashboard(manageableCount, rulesCount, skipMiniCharts = false) {
  const devices = getHardwareDevices();
  if (!devices.some((d) => d.id === state.dashMetric)) {
    state.dashMetric = "cpu";
  }

  if (dashSidebarCards) {
    const existing = Array.from(dashSidebarCards.children);
    const sameList =
      existing.length === devices.length &&
      devices.every((d, i) => existing[i].dataset.metric === d.id);

    if (!sameList) {
      const frag = document.createDocumentFragment();
      for (const dev of devices) {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = dev.id === state.dashMetric ? "perf-card active" : "perf-card";
        btn.dataset.metric = dev.id;
        btn.innerHTML = `
          <div class="perf-mini-chart"><canvas></canvas></div>
          <div class="perf-card-info">
            <div class="perf-card-title"></div>
            <div class="perf-card-sub"></div>
            <div class="perf-card-sub"></div>
          </div>
        `;
        btn.addEventListener("click", () => {
          state.dashMetric = dev.id;
          renderDashboard(
            state.processes.filter(isProcessManageable).length,
            state.config.rules.length,
            true
          );
        });
        frag.appendChild(btn);
      }
      dashSidebarCards.replaceChildren(frag);
    }

    Array.from(dashSidebarCards.children).forEach((card, i) => {
      const dev = devices[i];
      card.classList.toggle("active", dev.id === state.dashMetric);
      if (!skipMiniCharts) {
        const info = card.querySelector(".perf-card-info");
        info.children[0].textContent = dev.title;
        info.children[1].textContent = dev.sub1;
        info.children[2].textContent = dev.sub2;
        info.children[2].classList.toggle("hidden", !dev.sub2);

        const miniCanvas = card.querySelector("canvas");
        const col = PERF_COLORS[dev.kind] || PERF_COLORS.cpu;
        drawPerfChart(miniCanvas, state.perfHistory.get(dev.id) || [0, 0], col.stroke, col.fill, false);
      }
    });
  }

  const activeDev = devices.find((d) => d.id === state.dashMetric) || devices[0];
  dashMetricTitle.textContent = activeDev.title;
  dashHardwareName.textContent = activeDev.hardwareName;
  dashAxisLeft.textContent = activeDev.axisLeft;
  dashAxisRight.textContent = activeDev.axisRight;

  if (dashKpiGrid) {
    const existing = Array.from(dashKpiGrid.children);
    const sameKpis =
      existing.length === activeDev.kpis.length &&
      activeDev.kpis.every(([lbl], i) => existing[i].dataset.lbl === lbl);
    if (sameKpis) {
      activeDev.kpis.forEach(([, val], i) => {
        const valEl = existing[i].children[1];
        if (valEl && valEl.textContent !== val) valEl.textContent = val;
      });
    } else {
      const kpiFrag = document.createDocumentFragment();
      for (const [lbl, val] of activeDev.kpis) {
        const item = document.createElement("div");
        item.className = "dash-kpi-item";
        item.dataset.lbl = lbl;
        item.innerHTML = `
          <span class="dash-kpi-lbl">${escapeHtml(lbl)}</span>
          <span class="dash-kpi-val">${escapeHtml(val)}</span>
        `;
        kpiFrag.appendChild(item);
      }
      dashKpiGrid.replaceChildren(kpiFrag);
    }
  }

  if (dashSpecList) {
    const existing = Array.from(dashSpecList.children);
    const sameSpecs =
      existing.length === activeDev.specs.length &&
      activeDev.specs.every(([lbl], i) => existing[i].dataset.lbl === lbl);
    if (sameSpecs) {
      activeDev.specs.forEach(([, val], i) => {
        const valEl = existing[i].children[1];
        if (valEl && valEl.textContent !== val) valEl.textContent = val;
      });
    } else {
      const specFrag = document.createDocumentFragment();
      for (const [lbl, val] of activeDev.specs) {
        const row = document.createElement("div");
        row.className = "dash-spec-row";
        row.dataset.lbl = lbl;
        row.innerHTML = `
          <span class="dash-spec-lbl">${escapeHtml(lbl)}:</span>
          <span class="dash-spec-val">${escapeHtml(val)}</span>
        `;
        specFrag.appendChild(row);
      }
      dashSpecList.replaceChildren(specFrag);
    }
  }

  const activeColor = PERF_COLORS[activeDev.kind] || PERF_COLORS.cpu;
  drawPerfChart(
    mainPerfChart,
    state.perfHistory.get(activeDev.id) || [0, 0],
    activeColor.stroke,
    activeColor.fill,
    true
  );
  requestAnimationFrame(syncDashScrollbar);
}

function isProcessManageable(p) {
  if (p.is_protected) return false;
  if (!state.service_online && !p.can_modify) return false;
  return true;
}

function renderAll() {
  const manageableCount = state.processes.filter(isProcessManageable).length;
  const rulesCount = state.config.rules.length;
  const statusClass = !state.service_online
    ? "offline"
    : state.config.enforce_enabled
      ? "online"
      : "paused";

  if (btnTopStatus && txtTopStatus) {
    btnTopStatus.className = `top-status-pill ${statusClass}`;
    txtTopStatus.textContent = !state.service_online
      ? "Service Offline"
      : state.config.enforce_enabled
        ? "Auto-Enforce ON"
        : "Enforce Paused";
  }
  if (shieldBadge) {
    shieldBadge.className = `brand-status-dot ${statusClass}`;
  }

  if (state.activeTab === "dashboard") {
    renderDashboard(manageableCount, rulesCount);
  }

  if (state.activeTab === "settings") {
    swAutoEnforce.checked = state.service_online && state.config.enforce_enabled;
    swAutoEnforce.disabled = !state.service_online;
    txtAboutSvc.textContent = state.service_online ? "Active" : "Inactive";
    txtAboutSvc.classList.toggle("offline", !state.service_online);
  }

  if (state.activeTab === "processes") {
    renderProcesses();
  } else if (state.activeTab === "rules") {
    renderRules();
  }
}

function renderProcesses() {
  const q = state.searchQuery;
  const filtered = state.processes.filter((p) => {
    if (!isProcessManageable(p)) return false;
    if (!q) return true;
    return p.name.toLowerCase().includes(q) || String(p.pid).includes(q);
  });

  const totalPages = Math.max(1, Math.ceil(filtered.length / state.procPageSize));
  if (state.procPage > totalPages) state.procPage = totalPages;
  if (state.procPage < 1) state.procPage = 1;
  const start = (state.procPage - 1) * state.procPageSize;
  const pageItems = filtered.slice(start, start + state.procPageSize);

  const rangeSummary =
    filtered.length === 0
      ? "No processes found"
      : totalPages === 1
        ? `Showing ${filtered.length} process${filtered.length === 1 ? "" : "es"}`
        : `Showing ${start + 1}–${start + pageItems.length} of ${filtered.length} processes`;

  const existingRows = Array.from(procTableBody.children);
  const sameRows =
    existingRows.length === pageItems.length &&
    pageItems.every((p, i) => existingRows[i].dataset.pid === String(p.pid));

  if (sameRows) {
    pageItems.forEach((proc, i) => {
      const tr = existingRows[i];
      const memText = `${proc.memory_mb} MB`;
      const prioRaw = proc.priority || "Normal";
      if (tr.children[2].textContent !== memText) tr.children[2].textContent = memText;
      if (tr.children[3].dataset.prio !== prioRaw) {
        tr.children[3].dataset.prio = prioRaw;
        tr.children[3].replaceChildren(createPriorityBadge(prioRaw));
      }
    });
    renderProcPagination(totalPages, rangeSummary);
    requestAnimationFrame(syncProcScrollbar);
    return;
  }

  const frag = document.createDocumentFragment();
  const missingPaths = new Set();
  if (!state.iconCache.has("__default__")) {
    missingPaths.add("__default__");
  }

  for (const proc of pageItems) {
    const tr = document.createElement("tr");
    tr.dataset.pid = String(proc.pid);

    const tdName = document.createElement("td");
    const nameWrap = document.createElement("div");
    nameWrap.className = "proc-name-cell";

    const iconKey = proc.exe_path ? proc.exe_path.toLowerCase() : "__default__";
    if (proc.exe_path && !state.iconCache.has(iconKey)) {
      missingPaths.add(proc.exe_path);
    }
    const cachedSrc = state.iconCache.get(iconKey) || state.iconCache.get("__default__") || "";

    const img = document.createElement("img");
    img.className = cachedSrc ? "proc-icon" : "proc-icon placeholder";
    img.alt = "";
    img.decoding = "async";
    img.dataset.iconKey = iconKey;
    if (cachedSrc) img.src = cachedSrc;

    const nameSpan = document.createElement("span");
    nameSpan.className = "proc-name-text";
    nameSpan.textContent = proc.name;

    nameWrap.appendChild(img);
    nameWrap.appendChild(nameSpan);
    tdName.appendChild(nameWrap);
    tr.appendChild(tdName);

    const tdPid = document.createElement("td");
    tdPid.textContent = proc.pid;
    tr.appendChild(tdPid);

    const tdMem = document.createElement("td");
    tdMem.textContent = `${proc.memory_mb} MB`;
    tr.appendChild(tdMem);

    const tdPrio = document.createElement("td");
    const prioRaw = proc.priority || "Normal";
    tdPrio.dataset.prio = prioRaw;
    tdPrio.appendChild(createPriorityBadge(prioRaw));
    tr.appendChild(tdPrio);

    const tdCores = document.createElement("td");
    if (proc.is_protected) {
      tdCores.textContent = "Protected";
      tdCores.style.color = "var(--text-secondary)";
    } else {
      const btn = document.createElement("button");
      btn.className = "action-icon-btn";
      btn.dataset.tooltip = "Configure CPU cores and priority";
      btn.dataset.tooltipPos = "left";
      btn.innerHTML = `<img src="assets/icons/file-pen.svg" alt="Edit" class="svg-icon svg-light" />`;
      btn.addEventListener("click", () => {
        const latest = state.processes.find((p) => p.pid === proc.pid) || proc;
        openAffinityModal(latest.name, latest.pid, latest.affinity_mask, latest.priority);
      });
      tdCores.appendChild(btn);
    }
    tr.appendChild(tdCores);

    frag.appendChild(tr);
  }

  procTableBody.replaceChildren(frag);
  renderProcPagination(totalPages, rangeSummary);
  requestAnimationFrame(syncProcScrollbar);

  if (missingPaths.size > 0) {
    loadMissingProcessIcons(Array.from(missingPaths));
  }
}

async function loadMissingProcessIcons(paths) {
  try {
    const icons = await invoke("get_process_icons", { paths });
    for (const [k, url] of Object.entries(icons)) {
      if (state.iconCache.size > 150) {
        for (const oldKey of state.iconCache.keys()) {
          if (oldKey !== "__default__") {
            state.iconCache.delete(oldKey);
            break;
          }
        }
      }
      state.iconCache.set(k, url);
    }
    const defaultUrl = state.iconCache.get("__default__") || "";
    [procTableBody, rulesTableBody].forEach((tbody) => {
      if (!tbody) return;
      tbody.querySelectorAll("img.proc-icon").forEach((img) => {
        const key = img.dataset.iconKey || "__default__";
        const src = state.iconCache.get(key) || defaultUrl;
        if (src) {
          img.src = src;
          img.classList.remove("placeholder");
        }
      });
    });
  } catch (_) {
    // Keep table responsive even if icon extraction fails
  }
}

function syncScrollbarThumb(scrollEl, trackEl, thumbEl, headerOffset, padY, minScrollTolerance) {
  if (!scrollEl || !trackEl || !thumbEl) return;
  const totalScrollable = scrollEl.scrollHeight - headerOffset;
  const visibleBody = scrollEl.clientHeight - headerOffset;
  const maxScroll = scrollEl.scrollHeight - scrollEl.clientHeight;

  if (maxScroll <= minScrollTolerance || visibleBody <= 0) {
    if (!trackEl.classList.contains("hidden")) trackEl.classList.add("hidden");
    if (scrollEl.style.overflowY !== "hidden") scrollEl.style.overflowY = "hidden";
    if (scrollEl.scrollTop !== 0) scrollEl.scrollTop = 0;
    return;
  }
  if (scrollEl.style.overflowY !== "auto") scrollEl.style.overflowY = "auto";
  if (trackEl.classList.contains("hidden")) trackEl.classList.remove("hidden");

  const trackHeight = Math.max(0, trackEl.clientHeight - padY * 2);
  const ratio = visibleBody / totalScrollable;
  const thumbHeight = Math.min(110, Math.max(40, Math.round(trackHeight * ratio)));
  const maxThumbTop = Math.max(0, trackHeight - thumbHeight);
  const scrollFraction = Math.min(1, Math.max(0, scrollEl.scrollTop / maxScroll));
  const thumbTop = padY + Math.round(maxThumbTop * scrollFraction);

  const hStr = `${thumbHeight}px`;
  const tStr = `translateY(${thumbTop}px)`;
  if (thumbEl.style.height !== hStr) thumbEl.style.height = hStr;
  if (thumbEl.style.transform !== tStr) thumbEl.style.transform = tStr;
}

function bindCustomScrollbar(scrollEl, trackEl, thumbEl, padY, syncFn) {
  if (!scrollEl || !trackEl || !thumbEl) return;
  let scrollRaf = 0;
  scrollEl.addEventListener(
    "scroll",
    () => {
      if (scrollRaf) return;
      scrollRaf = requestAnimationFrame(() => {
        scrollRaf = 0;
        syncFn();
      });
    },
    { passive: true }
  );

  let dragStartY = 0;
  let dragStartScrollTop = 0;
  let isDragging = false;

  thumbEl.addEventListener("mousedown", (e) => {
    e.preventDefault();
    e.stopPropagation();
    isDragging = true;
    dragStartY = e.clientY;
    dragStartScrollTop = scrollEl.scrollTop;
    thumbEl.classList.add("dragging");
    trackEl.classList.add("dragging");
  });

  document.addEventListener("mousemove", (e) => {
    if (!isDragging) return;
    const maxScroll = scrollEl.scrollHeight - scrollEl.clientHeight;
    const trackHeight = Math.max(1, trackEl.clientHeight - padY * 2 - thumbEl.offsetHeight);
    const deltaY = e.clientY - dragStartY;
    scrollEl.scrollTop = dragStartScrollTop + (deltaY / trackHeight) * maxScroll;
  });

  document.addEventListener("mouseup", () => {
    if (!isDragging) return;
    isDragging = false;
    thumbEl.classList.remove("dragging");
    trackEl.classList.remove("dragging");
  });

  trackEl.addEventListener("mousedown", (e) => {
    if (e.target === thumbEl) return;
    const rect = trackEl.getBoundingClientRect();
    const clickY = e.clientY - rect.top - thumbEl.offsetHeight / 2;
    const trackHeight = Math.max(1, trackEl.clientHeight - padY * 2 - thumbEl.offsetHeight);
    const fraction = Math.min(1, Math.max(0, clickY / trackHeight));
    const maxScroll = scrollEl.scrollHeight - scrollEl.clientHeight;
    scrollEl.scrollTop = fraction * maxScroll;
  });
}

function syncProcScrollbar() {
  syncScrollbarThumb(procTableWrap, procScrollbar, procScrollThumb, 46, 2, 8);
}

function syncRulesScrollbar() {
  syncScrollbarThumb(rulesTableWrap, rulesScrollbar, rulesScrollThumb, 46, 2, 8);
}

function syncCoresScrollbar() {
  syncScrollbarThumb(coresGrid, coresScrollbar, coresScrollThumb, 0, 4, 4);
}

function syncDashScrollbar() {
  syncScrollbarThumb(dashSidebarCards, dashScrollbar, dashScrollThumb, 0, 2, 4);
}

bindCustomScrollbar(procTableWrap, procScrollbar, procScrollThumb, 2, syncProcScrollbar);
bindCustomScrollbar(rulesTableWrap, rulesScrollbar, rulesScrollThumb, 2, syncRulesScrollbar);
bindCustomScrollbar(coresGrid, coresScrollbar, coresScrollThumb, 4, syncCoresScrollbar);
bindCustomScrollbar(dashSidebarCards, dashScrollbar, dashScrollThumb, 2, syncDashScrollbar);

function renderPaginationInto(containerEl, cur, totalPages, summaryText, onPage, hidePagerWhenSingle = false) {
  if (!containerEl) return;
  const showPager = !hidePagerWhenSingle || totalPages > 1;
  const paginationKey = `${cur}:${totalPages}:${showPager}:${summaryText}`;
  if (containerEl.dataset.key === paginationKey) return;
  containerEl.dataset.key = paginationKey;
  const frag = document.createDocumentFragment();

  const infoSpan = document.createElement("span");
  infoSpan.className = "table-footer-info";
  infoSpan.textContent = summaryText || "";
  frag.appendChild(infoSpan);

  if (!showPager) {
    containerEl.replaceChildren(frag);
    return;
  }

  const pagerWrap = document.createElement("div");
  pagerWrap.className = "table-footer-pager";

  const prev = document.createElement("button");
  prev.className = "page-btn page-nav-btn";
  prev.setAttribute("aria-label", "Previous page");
  prev.innerHTML = `<img src="assets/icons/chevron-left.svg" alt="Previous" class="svg-icon svg-light" />`;
  prev.disabled = cur <= 1;
  prev.addEventListener("click", () => onPage(cur - 1));
  pagerWrap.appendChild(prev);

  const pages = [];
  if (totalPages <= 7) {
    for (let i = 1; i <= totalPages; i++) pages.push(i);
  } else if (cur <= 4) {
    for (let i = 1; i <= 5; i++) pages.push(i);
    pages.push("...", totalPages);
  } else if (cur >= totalPages - 3) {
    pages.push(1, "...");
    for (let i = totalPages - 4; i <= totalPages; i++) pages.push(i);
  } else {
    pages.push(1, "...", cur - 1, cur, cur + 1, "...", totalPages);
  }

  const pageNumsWrap = document.createElement("div");
  pageNumsWrap.className = "page-numbers";

  for (const p of pages) {
    if (p === "...") {
      const span = document.createElement("span");
      span.className = "page-ellipsis";
      span.textContent = "...";
      pageNumsWrap.appendChild(span);
    } else {
      const btn = document.createElement("button");
      btn.className = p === cur ? "page-btn active" : "page-btn";
      btn.textContent = String(p);
      btn.addEventListener("click", () => onPage(p));
      pageNumsWrap.appendChild(btn);
    }
  }
  pagerWrap.appendChild(pageNumsWrap);

  const next = document.createElement("button");
  next.className = "page-btn page-nav-btn";
  next.setAttribute("aria-label", "Next page");
  next.innerHTML = `<img src="assets/icons/chevron-right.svg" alt="Next" class="svg-icon svg-light" />`;
  next.disabled = cur >= totalPages;
  next.addEventListener("click", () => onPage(cur + 1));
  pagerWrap.appendChild(next);

  frag.appendChild(pagerWrap);
  containerEl.replaceChildren(frag);
}

function renderProcPagination(totalPages, summaryText) {
  renderPaginationInto(procPagination, state.procPage, totalPages, summaryText, (nextPage) => {
    state.procPage = nextPage;
    if (procTableWrap) procTableWrap.scrollTop = 0;
    renderProcesses();
  }, true);
}

function createPriorityBadge(priority) {
  const raw = priority || "Unchanged";
  const key = raw.toLowerCase().replace(/\s+/g, "");
  const span = document.createElement("span");
  span.className = `prio-badge prio-${key}`;
  span.textContent = PRIORITY_LABELS[raw] || raw;
  return span;
}

function formatAffinityMask(mask) {
  if (!mask || mask <= 0) return "Unchanged";
  const total = Math.min(Math.max(state.stats.logical_cores || 8, 1), 64);
  const m = BigInt(mask);
  const allMask = (1n << BigInt(total)) - 1n;
  if ((m & allMask) === allMask) return "All Cores";
  let evenMask = 0n;
  let oddMask = 0n;
  let count = 0;
  for (let i = 0; i < total; i++) {
    const bit = 1n << BigInt(i);
    if (i % 2 === 0) evenMask |= bit;
    else oddMask |= bit;
    if ((m & bit) !== 0n) count++;
  }
  if ((m & allMask) === evenMask) return "Even Cores";
  if ((m & allMask) === oddMask) return "Odd Cores";
  return `${count} / ${total} Cores`;
}

function renderRules() {
  syncTopbarControls();
  const q = state.searchQuery;
  const rules = (state.config.rules || []).filter(
    (r) => !q || r.process_name.toLowerCase().includes(q)
  );
  const totalPages = Math.max(1, Math.ceil(rules.length / state.procPageSize));
  if (state.rulesPage > totalPages) state.rulesPage = totalPages;
  if (state.rulesPage < 1) state.rulesPage = 1;
  const start = (state.rulesPage - 1) * state.procPageSize;
  const pageItems = rules.slice(start, start + state.procPageSize);

  const frag = document.createDocumentFragment();
  const missingPaths = new Set();
  if (!state.iconCache.has("__default__")) {
    missingPaths.add("__default__");
  }

  for (const rule of pageItems) {
    const tr = document.createElement("tr");
    const matchedProc = (state.processes || []).find(
      (p) => p.name.toLowerCase() === rule.process_name.toLowerCase()
    );
    const ruleKey = rule.process_name.toLowerCase();
    if (matchedProc && matchedProc.exe_path) {
      saveRuleExePath(ruleKey, matchedProc.exe_path);
    }
    const exePath = (matchedProc && matchedProc.exe_path) || getRuleExePath(ruleKey);

    const tdName = document.createElement("td");
    const nameWrap = document.createElement("div");
    nameWrap.className = "proc-name-cell";
    const iconKey = exePath ? exePath.toLowerCase() : "__default__";
    if (exePath && !state.iconCache.has(iconKey)) {
      missingPaths.add(exePath);
    }
    const cachedSrc = state.iconCache.get(iconKey) || state.iconCache.get("__default__") || "";
    const img = document.createElement("img");
    img.className = cachedSrc ? "proc-icon" : "proc-icon placeholder";
    img.alt = "";
    img.decoding = "async";
    img.dataset.iconKey = iconKey;
    if (cachedSrc) img.src = cachedSrc;

    const nameSpan = document.createElement("span");
    nameSpan.className = "proc-name-text";
    nameSpan.textContent = rule.process_name;
    nameWrap.appendChild(img);
    nameWrap.appendChild(nameSpan);
    tdName.appendChild(nameWrap);
    tr.appendChild(tdName);

    const tdAffinity = document.createElement("td");
    tdAffinity.textContent = formatAffinityMask(rule.affinity_mask);
    tr.appendChild(tdAffinity);

    const tdPrio = document.createElement("td");
    tdPrio.appendChild(createPriorityBadge(rule.priority || "Unchanged"));
    tr.appendChild(tdPrio);

    const tdAction = document.createElement("td");
    const actWrap = document.createElement("div");
    actWrap.className = "rules-actions-cell";

    const editBtn = document.createElement("button");
    editBtn.className = "action-icon-btn";
    editBtn.dataset.tooltip = "Edit rule";
    editBtn.dataset.tooltipPos = "top";
    editBtn.innerHTML = `<img src="assets/icons/file-pen.svg" alt="Edit" class="svg-icon svg-light" />`;
    editBtn.addEventListener("click", () => {
      openAffinityModal(
        rule.process_name,
        matchedProc ? matchedProc.pid : null,
        rule.affinity_mask,
        rule.priority
      );
    });

    const delBtn = document.createElement("button");
    delBtn.className = "action-icon-btn rule-delete-btn";
    delBtn.dataset.tooltip = "Remove rule";
    delBtn.dataset.tooltipPos = "top";
    delBtn.innerHTML = `<img src="assets/icons/trash.svg" alt="Remove" class="svg-icon svg-light" />`;
    delBtn.addEventListener("click", () => {
      openDeleteRuleModal(rule.process_name);
    });

    actWrap.appendChild(editBtn);
    actWrap.appendChild(delBtn);
    tdAction.appendChild(actWrap);
    tr.appendChild(tdAction);
    frag.appendChild(tr);
  }

  const rulesSummary =
    rules.length === 0
      ? "No saved rules"
      : totalPages === 1
        ? `Showing ${rules.length} saved rule${rules.length === 1 ? "" : "s"}`
        : `Showing ${start + 1}–${start + pageItems.length} of ${rules.length} saved rules`;

  rulesTableBody.replaceChildren(frag);
  renderPaginationInto(rulesPagination, state.rulesPage, totalPages, rulesSummary, (nextPage) => {
    state.rulesPage = nextPage;
    if (rulesTableWrap) rulesTableWrap.scrollTop = 0;
    renderRules();
  }, true);
  requestAnimationFrame(syncRulesScrollbar);

  if (missingPaths.size > 0) {
    loadMissingProcessIcons(Array.from(missingPaths));
  }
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

function loadRuleExePaths() {
  try {
    return JSON.parse(localStorage.getItem("pz_rule_exe_paths") || "{}");
  } catch (_) {
    return {};
  }
}

function getRuleExePath(procNameLower) {
  const map = loadRuleExePaths();
  return map[procNameLower] || null;
}

function saveRuleExePath(procName, exePath) {
  if (!procName || !exePath) return;
  const key = procName.toLowerCase();
  const map = loadRuleExePaths();
  if (map[key] === exePath) return;
  map[key] = exePath;
  try {
    localStorage.setItem("pz_rule_exe_paths", JSON.stringify(map));
  } catch (_) {}
}

async function pickExeAndAddRule() {
  const selected = await open({
    multiple: false,
    filters: [{ name: "Executable", extensions: ["exe"] }],
  });
  if (selected && typeof selected === "string") {
    const fileName = selected.split(/[\\/]/).pop().replace(/\.exe$/i, "");
    saveRuleExePath(fileName, selected);
    const existing = state.config.rules.find(
      (r) => r.process_name.toLowerCase() === fileName.toLowerCase()
    );
    openAffinityModal(
      fileName,
      null,
      existing ? existing.affinity_mask : null,
      existing ? existing.priority : "High"
    );
  }
}

function setPrioDropdownOpen(open) {
  if (!prioDropdown || !prioDropdownMenu || !coresSection) return;
  prioDropdown.classList.toggle("open", open);
  prioDropdownMenu.classList.toggle("hidden", !open);
  coresSection.classList.toggle("blurred", open);
}

function renderPrioDropdownMenu() {
  if (!prioDropdownMenu || !prioDropdownLabel || !state.affinityTarget) return;
  const cur = state.affinityTarget.priority || "Normal";
  prioDropdownLabel.textContent = PRIORITY_LABELS[cur] || cur;
  const frag = document.createDocumentFragment();
  for (const p of PRIORITIES) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = p.toLowerCase() === cur.toLowerCase()
      ? "custom-dropdown-option active"
      : "custom-dropdown-option";
    btn.textContent = PRIORITY_LABELS[p] || p;
    btn.addEventListener("click", (e) => {
      e.stopPropagation();
      state.affinityTarget.priority = p;
      renderPrioDropdownMenu();
      setPrioDropdownOpen(false);
    });
    frag.appendChild(btn);
  }
  prioDropdownMenu.replaceChildren(frag);
}

function openAffinityModal(processName, pid, initialMask, initialPriority = "Normal") {
  const coreCount = Math.min(Math.max(state.stats.logical_cores || 8, 1), 64);
  const mask = initialMask && initialMask > 0 ? BigInt(initialMask) : ~0n;
  const cores = Array.from({ length: coreCount }, (_, i) => (mask & (1n << BigInt(i))) !== 0n);

  const matchedPriority =
    PRIORITIES.find((p) => p.toLowerCase() === String(initialPriority || "Normal").toLowerCase()) ||
    "Normal";

  state.affinityTarget = { processName, pid, cores, priority: matchedPriority };
  affinityTargetName.textContent = pid
    ? `Configure Cores and Priority for ${processName} (PID ${pid})`
    : `Configure Cores and Priority for ${processName} (Auto-Start)`;

  setPrioDropdownOpen(false);
  renderPrioDropdownMenu();
  if (coresGrid) coresGrid.scrollTop = 0;
  renderCoreTiles();
  affinityOverlay.classList.remove("hidden");
  requestAnimationFrame(syncCoresScrollbar);
}

function updatePresetActiveState() {
  if (!state.affinityTarget) return;
  const { cores } = state.affinityTarget;
  const isAll = cores.every(Boolean);
  const isEven = !isAll && cores.every((v, i) => v === (i % 2 === 0));
  const isOdd = !isAll && cores.every((v, i) => v === (i % 2 !== 0));
  btnCoresAll.classList.toggle("active", isAll);
  btnCoresEven.classList.toggle("active", isEven);
  btnCoresOdd.classList.toggle("active", isOdd);

  if (presetIndicator) {
    if (isAll) {
      presetIndicator.style.opacity = "1";
      presetIndicator.style.transform = "translateX(0%)";
    } else if (isEven) {
      presetIndicator.style.opacity = "1";
      presetIndicator.style.transform = "translateX(100%)";
    } else if (isOdd) {
      presetIndicator.style.opacity = "1";
      presetIndicator.style.transform = "translateX(200%)";
    } else {
      presetIndicator.style.opacity = "0";
    }
  }
}

function renderCoreTiles() {
  const { cores } = state.affinityTarget;
  const existing = Array.from(coresGrid.children);
  if (existing.length === cores.length) {
    cores.forEach((active, idx) => {
      existing[idx].className = active ? "core-tile active" : "core-tile";
    });
  } else {
    const frag = document.createDocumentFragment();
    cores.forEach((active, idx) => {
      const tile = document.createElement("div");
      tile.className = active ? "core-tile active" : "core-tile";
      tile.innerHTML = `
        <img src="assets/icons/check-fill.svg" alt="" class="core-check svg-icon" />
        <div class="core-lbl">CORE</div>
        <div class="core-num">${idx}</div>
      `;
      tile.addEventListener("click", () => {
        const cur = state.affinityTarget?.cores;
        if (!cur) return;
        cur[idx] = !cur[idx];
        renderCoreTiles();
      });
      frag.appendChild(tile);
    });
    coresGrid.replaceChildren(frag);
  }
  updatePresetActiveState();
  requestAnimationFrame(syncCoresScrollbar);
}

function openRealtimeModal(processName, pid, mask = null) {
  state.realtimeTarget = { processName, pid, mask };
  realtimeMsg.textContent = `Setting '${processName}' to Realtime priority can starve Windows mouse/keyboard threads and freeze your PC. Use 'High' for games instead.`;
  realtimeOverlay.classList.remove("hidden");
  syncMsgboxDetails(realtimeMsg, btnRealtimeDetails);
}

function openDeleteRuleModal(processName) {
  pendingDeleteRuleName = processName;
  deleteRuleMsg.textContent = `Are you sure you want to remove the saved profile for '${processName}'? The background service will no longer auto-enforce rules for this process.`;
  deleteRuleOverlay.classList.remove("hidden");
  syncMsgboxDetails(deleteRuleMsg, btnDeleteRuleDetails);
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
document.getElementById("btnClose").addEventListener("click", () => invoke("handle_close_request"));
if (btnTopStatus) {
  btnTopStatus.addEventListener("click", toggleAutoEnforce);
}

// Sidebar Nav
navs.dashboard.addEventListener("click", () => switchTab("dashboard"));
navs.processes.addEventListener("click", () => switchTab("processes"));
navs.rules.addEventListener("click", () => switchTab("rules"));
navs.settings.addEventListener("click", () => switchTab("settings"));

// Sub-view buttons & Settings
document.getElementById("btnDashAddRule").addEventListener("click", pickExeAndAddRule);
document.getElementById("btnRefreshProc").addEventListener("click", async (e) => {
  const btn = e.currentTarget;
  btn.classList.remove("spinning");
  void btn.offsetWidth;
  btn.classList.add("spinning");
  await refreshAll();
  setTimeout(() => btn.classList.remove("spinning"), 480);
});

const settingsPages = {
  root: document.getElementById("spaneRoot"),
  general: document.getElementById("spaneGeneral"),
  appearance: document.getElementById("spaneAppearance"),
  safety: document.getElementById("spaneSafety"),
  about: document.getElementById("spaneAbout"),
};

function openSettingsPage(pageKey) {
  Object.keys(settingsPages).forEach((k) => {
    if (settingsPages[k]) settingsPages[k].classList.toggle("hidden", k !== pageKey);
  });
}

document.getElementById("snavGeneral")?.addEventListener("click", () => openSettingsPage("general"));
document.getElementById("snavAppearance")?.addEventListener("click", () => openSettingsPage("appearance"));
document.getElementById("snavSafety")?.addEventListener("click", () => openSettingsPage("safety"));
document.getElementById("snavAbout")?.addEventListener("click", () => openSettingsPage("about"));
document.querySelectorAll("[data-settings-back]").forEach((btn) => {
  btn.addEventListener("click", () => openSettingsPage("root"));
});

// Appearance Theme Controller (Follow System / Light / Dark)
const themeSegIndicator = document.getElementById("themeSegIndicator");
const txtThemeActiveBadge = document.getElementById("txtThemeActiveBadge");
const themeSegButtons = Array.from(document.querySelectorAll("[data-theme-opt]"));
const systemThemeMq = window.matchMedia ? window.matchMedia("(prefers-color-scheme: light)") : null;
let currentThemePref = "dark";

function resolveEffectiveTheme(pref) {
  if (pref === "light") return "light";
  if (pref === "dark") return "dark";
  return systemThemeMq && systemThemeMq.matches ? "light" : "dark";
}

function applyThemeMode(pref, persist = true) {
  currentThemePref = pref === "light" || pref === "dark" || pref === "system" ? pref : "dark";
  if (persist) {
    try {
      localStorage.setItem("pz_theme_mode", currentThemePref);
    } catch (_) {}
  }

  const effective = resolveEffectiveTheme(currentThemePref);
  document.documentElement.dataset.theme = effective;
  invoke("set_native_theme", { mode: currentThemePref }).catch(() => {});

  const idxMap = { system: 0, light: 1, dark: 2 };
  if (themeSegIndicator) {
    themeSegIndicator.style.transform = `translateX(${(idxMap[currentThemePref] ?? 2) * 100}%)`;
  }
  themeSegButtons.forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.themeOpt === currentThemePref);
  });
  if (txtThemeActiveBadge) {
    const label = effective === "light" ? "Light Mode" : "Dark Mode";
    txtThemeActiveBadge.textContent = currentThemePref === "system" ? `${label} (System)` : label;
  }

  if (state.activeTab === "dashboard") {
    renderDashboard();
  }
}

themeSegButtons.forEach((btn) => {
  btn.addEventListener("click", () => {
    applyThemeMode(btn.dataset.themeOpt, true);
  });
});

if (systemThemeMq && systemThemeMq.addEventListener) {
  systemThemeMq.addEventListener("change", () => {
    if (currentThemePref === "system") {
      applyThemeMode("system", false);
    }
  });
}

try {
  applyThemeMode(localStorage.getItem("pz_theme_mode") || "dark", false);
} catch (_) {
  applyThemeMode("dark", false);
}

swAutoEnforce.addEventListener("change", toggleAutoEnforce);

function syncSystemTrayToggle(enabled, persist = true) {
  const on = Boolean(enabled);
  if (swSystemTray) swSystemTray.checked = on;
  if (persist) {
    try {
      localStorage.setItem("pz_system_tray", on ? "true" : "false");
    } catch (_) {}
  }
  invoke("set_system_tray_enabled", { enabled: on }).catch(() => {});
}

if (swSystemTray) {
  swSystemTray.addEventListener("change", () => {
    syncSystemTrayToggle(swSystemTray.checked, true);
  });
}

try {
  syncSystemTrayToggle(localStorage.getItem("pz_system_tray") === "true", false);
} catch (_) {
  syncSystemTrayToggle(false, false);
}

if (window.__TAURI__?.event?.listen) {
  window.__TAURI__.event.listen("navigate-tab", (e) => {
    const tab = e?.payload;
    if (tab && views[tab]) {
      switchTab(tab);
      if (tab === "settings") openSettingsPage("root");
    }
  });

  const alreadyRunningModal = document.getElementById("alreadyRunningModal");
  const alreadyRunningTitle = document.getElementById("alreadyRunningTitle");
  const alreadyRunningMsg = document.getElementById("alreadyRunningMsg");
  const btnAlreadyRunningOk = document.getElementById("btnAlreadyRunningOk");

  const closeAlreadyRunningModal = () => {
    alreadyRunningModal?.classList.add("hidden");
  };

  btnAlreadyRunningOk?.addEventListener("click", closeAlreadyRunningModal);
  alreadyRunningModal?.addEventListener("click", (ev) => {
    if (ev.target === alreadyRunningModal) closeAlreadyRunningModal();
  });

  window.__TAURI__.event.listen("second-instance-launch", (e) => {
    const wasInTray = Boolean(e?.payload);
    if (alreadyRunningTitle && alreadyRunningMsg && alreadyRunningModal) {
      alreadyRunningTitle.textContent = wasInTray
        ? "Already Running in System Tray"
        : "Process Zen - Forge is Already Running";
      alreadyRunningMsg.textContent = wasInTray
        ? "Process Zen - Forge was already running in your Windows system tray. The window has been brought back to the front."
        : "An instance of Process Zen - Forge is already open on your desktop.";
      alreadyRunningModal.classList.remove("hidden");
      btnAlreadyRunningOk?.focus();
    }
  });
}
swRealtimeWarn.addEventListener("change", () => {
  state.realtimeWarn = swRealtimeWarn.checked;
});
document.getElementById("btnAboutRefresh")?.addEventListener("click", async () => {
  await refreshAll();
  setBanner(state.service_online ? "Background engine is active" : "Background engine is inactive", !state.service_online);
});

function updateSearchBtnIcon() {
  if (!btnTopSearch) return;
  const typed = txtSearch.value.trim().toLowerCase();
  const isShowingClear = state.searchQuery.length > 0 && typed === state.searchQuery;
  const nextLabel = isShowingClear ? "Clear search" : "Search";
  btnTopSearch.dataset.tooltip = nextLabel;
  if (tooltipCtrl && tooltipCtrl.activeEl === btnTopSearch) {
    tooltipCtrl.refresh(btnTopSearch);
  }
  btnTopSearch.innerHTML = `<img src="assets/icons/${isShowingClear ? "x" : "search"}.svg" alt="${isShowingClear ? "Clear" : "Search"}" class="svg-icon svg-dark" />`;
}

function commitSearch() {
  state.searchQuery = txtSearch.value.trim().toLowerCase();
  state.procPage = 1;
  state.rulesPage = 1;
  if (procTableWrap) procTableWrap.scrollTop = 0;
  if (rulesTableWrap) rulesTableWrap.scrollTop = 0;
  updateSearchBtnIcon();
  renderProcesses();
  renderRules();
}

txtSearch.addEventListener("input", () => {
  updateSearchBtnIcon();
});

txtSearch.addEventListener("keydown", (e) => {
  if (e.key === "Enter") {
    e.preventDefault();
    commitSearch();
  }
});

if (btnTopSearch) {
  btnTopSearch.addEventListener("click", () => {
    const typed = txtSearch.value.trim().toLowerCase();
    const isShowingClear = state.searchQuery.length > 0 && typed === state.searchQuery;
    if (isShowingClear) {
      txtSearch.value = "";
      commitSearch();
    } else {
      commitSearch();
    }
    txtSearch.focus();
  });
}

// Affinity Modal Buttons & Custom Priority Dropdown
if (prioDropdownBtn) {
  prioDropdownBtn.addEventListener("click", (e) => {
    e.stopPropagation();
    const isOpen = prioDropdown.classList.contains("open");
    setPrioDropdownOpen(!isOpen);
  });
}
document.addEventListener("click", (e) => {
  if (prioDropdown && !prioDropdown.contains(e.target)) {
    setPrioDropdownOpen(false);
  }
});

btnCoresAll.addEventListener("click", () => {
  state.affinityTarget.cores.fill(true);
  renderCoreTiles();
});
btnCoresEven.addEventListener("click", () => {
  state.affinityTarget.cores = state.affinityTarget.cores.map((_, i) => i % 2 === 0);
  renderCoreTiles();
});
btnCoresOdd.addEventListener("click", () => {
  state.affinityTarget.cores = state.affinityTarget.cores.map((_, i) => i % 2 !== 0);
  renderCoreTiles();
});
document.getElementById("btnAffinityCancel").addEventListener("click", () => {
  setPrioDropdownOpen(false);
  affinityOverlay.classList.add("hidden");
});
document.getElementById("btnAffinityClose").addEventListener("click", () => {
  setPrioDropdownOpen(false);
  affinityOverlay.classList.add("hidden");
});
document.getElementById("btnAffinityApply").addEventListener("click", async () => {
  const { processName, pid, cores, priority } = state.affinityTarget;
  let mask = 0n;
  cores.forEach((active, i) => {
    if (active) mask |= 1n << BigInt(i);
  });
  if (mask === 0n) {
    setBanner("Please select at least 1 CPU core.", true);
    return;
  }
  const chosenPriority = priority || null;
  setPrioDropdownOpen(false);
  affinityOverlay.classList.add("hidden");
  if (chosenPriority === "Realtime" && state.realtimeWarn) {
    openRealtimeModal(processName, pid, Number(mask));
    return;
  }
  await saveAndApplyRule(processName, Number(mask), chosenPriority, pid);
});

// Realtime Warning Modal Buttons
document.getElementById("btnRealtimeUseHigh").addEventListener("click", async () => {
  const { processName, pid, mask } = state.realtimeTarget;
  realtimeOverlay.classList.add("hidden");
  await saveAndApplyRule(processName, mask ?? null, "High", pid);
});
document.getElementById("btnRealtimeProceed").addEventListener("click", async () => {
  const { processName, pid, mask } = state.realtimeTarget;
  realtimeOverlay.classList.add("hidden");
  await saveAndApplyRule(processName, mask ?? null, "Realtime", pid);
});
document.getElementById("btnRealtimeCancel").addEventListener("click", () => {
  realtimeOverlay.classList.add("hidden");
});

// Delete Rule Confirmation Modal Buttons
function closeDeleteRuleModal() {
  pendingDeleteRuleName = null;
  deleteRuleOverlay.classList.add("hidden");
}
document.getElementById("btnDeleteRuleCancel")?.addEventListener("click", closeDeleteRuleModal);
document.getElementById("btnDeleteRuleClose")?.addEventListener("click", closeDeleteRuleModal);
deleteRuleOverlay.addEventListener("click", (e) => {
  if (e.target === deleteRuleOverlay) closeDeleteRuleModal();
});
document.getElementById("btnDeleteRuleConfirm").addEventListener("click", async () => {
  if (!pendingDeleteRuleName) return;
  const targetName = pendingDeleteRuleName;
  closeDeleteRuleModal();
  const res = await invoke("remove_rule", { processName: targetName });
  setBanner(res.message, !res.ok);
  await refreshAll();
});

// Spotlight Hover on Bento & Quick Cards
document.querySelectorAll(".spotlight-card").forEach((card) => {
  card.addEventListener("mousemove", (e) => {
    const rect = card.getBoundingClientRect();
    card.style.setProperty("--mx", `${e.clientX - rect.left}px`);
    card.style.setProperty("--my", `${e.clientY - rect.top}px`);
  });
});

window.addEventListener("resize", () => {
  moveNavIndicator(state.activeTab);
  if (tooltipCtrl) tooltipCtrl.hide(true);
});

// ============================================================================
// FLOATING TOOLTIP CONTROLLER (Warm Handoff, Interruptible, Edge-Clamped)
// ============================================================================
const tooltipCtrl = (() => {
  const el = document.getElementById("appTooltip");
  if (!el) return null;

  const WARMUP_MS = 260;
  const HANDOFF_WINDOW_MS = 220;
  const GAP = 10;
  const EDGE_INSET = 14;

  let activeEl = null;
  let showTimer = null;
  let warmUntil = 0;
  let isVisible = false;

  function findTarget(node) {
    if (!node || !(node instanceof Element)) return null;
    const hit = node.closest("[data-tooltip], [title]");
    if (!hit) return null;
    // Promote any native [title] to data-tooltip so the OS tooltip never appears
    if (hit.hasAttribute("title")) {
      const t = hit.getAttribute("title");
      if (t && !hit.dataset.tooltip) hit.dataset.tooltip = t;
      hit.removeAttribute("title");
    }
    if (!hit.dataset.tooltip || hit.disabled) return null;
    return hit;
  }

  function getBounds() {
    const shell = document.querySelector(".app-shell");
    if (shell) return shell.getBoundingClientRect();
    return {
      left: 0,
      top: 0,
      right: window.innerWidth,
      bottom: window.innerHeight,
    };
  }

  function computeCoords(rect, tipW, tipH, pos) {
    switch (pos) {
      case "bottom":
        return { x: rect.left + (rect.width - tipW) / 2, y: rect.bottom + GAP };
      case "right":
        return { x: rect.right + GAP, y: rect.top + (rect.height - tipH) / 2 };
      case "left":
        return { x: rect.left - tipW - GAP, y: rect.top + (rect.height - tipH) / 2 };
      case "top":
      default:
        return { x: rect.left + (rect.width - tipW) / 2, y: rect.top - tipH - GAP };
    }
  }

  function positionFor(target, glide) {
    const text = target.dataset.tooltip;
    if (!text) return false;
    el.textContent = text;

    const bounds = getBounds();
    const rect = target.getBoundingClientRect();
    if (rect.width === 0 && rect.height === 0) return false;

    const preferred = target.dataset.tooltipPos || "top";
    const tipW = el.offsetWidth;
    const tipH = el.offsetHeight;

    let pos = preferred;
    let { x, y } = computeCoords(rect, tipW, tipH, pos);

    // Auto-flip if preferred side collides with window bounds
    if (pos === "top" && y < bounds.top + EDGE_INSET) {
      pos = "bottom";
      ({ x, y } = computeCoords(rect, tipW, tipH, pos));
    } else if (pos === "bottom" && y + tipH > bounds.bottom - EDGE_INSET) {
      pos = "top";
      ({ x, y } = computeCoords(rect, tipW, tipH, pos));
    } else if (pos === "right" && x + tipW > bounds.right - EDGE_INSET) {
      pos = "left";
      ({ x, y } = computeCoords(rect, tipW, tipH, pos));
    } else if (pos === "left" && x < bounds.left + EDGE_INSET) {
      pos = "right";
      ({ x, y } = computeCoords(rect, tipW, tipH, pos));
    }

    // Clamp inside safe .app-shell bounds
    const minX = bounds.left + EDGE_INSET;
    const maxX = bounds.right - EDGE_INSET - tipW;
    const minY = bounds.top + EDGE_INSET;
    const maxY = bounds.bottom - EDGE_INSET - tipH;
    x = Math.round(Math.min(Math.max(x, minX), Math.max(minX, maxX)));
    y = Math.round(Math.min(Math.max(y, minY), Math.max(minY, maxY)));

    // Aim pointer arrow directly at the anchor center even when box is edge-clamped
    const anchorCenterX = rect.left + rect.width / 2;
    const anchorCenterY = rect.top + rect.height / 2;
    const arrowX = Math.round(Math.min(Math.max(anchorCenterX - x, 14), Math.max(14, tipW - 14)));
    const arrowY = Math.round(Math.min(Math.max(anchorCenterY - y, 12), Math.max(12, tipH - 12)));

    el.classList.toggle("is-gliding", Boolean(glide));
    el.dataset.pos = pos;
    el.style.setProperty("--arrow-x", `${arrowX}px`);
    el.style.setProperty("--arrow-y", `${arrowY}px`);
    el.style.left = `${x}px`;
    el.style.top = `${y}px`;
    return true;
  }

  function show(target, immediate = false) {
    clearTimeout(showTimer);
    const wasVisible = isVisible;
    const isWarm = wasVisible || performance.now() < warmUntil;
    const delay = immediate || isWarm ? 0 : WARMUP_MS;

    const commit = () => {
      if (!target.isConnected || target.disabled) {
        hide(true);
        return;
      }
      if (activeEl && activeEl !== target) {
        activeEl.removeAttribute("aria-describedby");
      }
      activeEl = target;
      const ok = positionFor(target, wasVisible);
      if (!ok) {
        hide(true);
        return;
      }
      target.setAttribute("aria-describedby", "appTooltip");
      el.setAttribute("aria-hidden", "false");
      if (!wasVisible) {
        // Force style flush so enter animation starts cleanly from anchor origin
        void el.offsetWidth;
      }
      el.classList.add("is-visible");
      isVisible = true;
    };

    if (delay === 0) {
      commit();
    } else {
      activeEl = target;
      showTimer = setTimeout(commit, delay);
    }
  }

  function hide(resetWarm = false) {
    clearTimeout(showTimer);
    showTimer = null;
    if (activeEl) {
      activeEl.removeAttribute("aria-describedby");
      activeEl = null;
    }
    if (isVisible) {
      warmUntil = resetWarm ? 0 : performance.now() + HANDOFF_WINDOW_MS;
      isVisible = false;
    } else if (resetWarm) {
      warmUntil = 0;
    }
    el.classList.remove("is-visible", "is-gliding");
    el.setAttribute("aria-hidden", "true");
  }

  function refresh(target) {
    if (isVisible && activeEl === target) {
      positionFor(target, true);
    }
  }

  document.addEventListener("pointerover", (e) => {
    const target = findTarget(e.target);
    if (!target) return;
    if (target === activeEl && isVisible) return;
    show(target, false);
  });

  document.addEventListener("pointerout", (e) => {
    if (!activeEl) return;
    const related = e.relatedTarget;
    if (related instanceof Node && activeEl.contains(related)) return;
    const nextTarget = findTarget(related);
    if (nextTarget && nextTarget !== activeEl) {
      // Seamless handoff to adjacent control
      show(nextTarget, true);
      return;
    }
    hide(false);
  });

  // Kill latency & never block interactions: dismiss immediately on press, scroll, Escape, or blur
  document.addEventListener("pointerdown", () => hide(true), true);
  document.addEventListener("scroll", () => hide(true), true);
  window.addEventListener("blur", () => hide(true));
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && isVisible) hide(true);
  });

  // Keyboard accessibility (focus-visible)
  document.addEventListener("focusin", (e) => {
    const target = findTarget(e.target);
    if (!target) return;
    try {
      if (target.matches(":focus-visible")) {
        show(target, true);
      }
    } catch (_) {
      show(target, true);
    }
  });

  document.addEventListener("focusout", (e) => {
    if (activeEl && (e.target === activeEl || activeEl.contains(e.target))) {
      hide(true);
    }
  });

  return {
    get activeEl() {
      return activeEl;
    },
    refresh,
    hide,
  };
})();

// Initial Load
moveNavIndicator(state.activeTab);
refreshAll();
setTimeout(prewarmProcessesOnce, 1200);
setInterval(() => {
  if (document.hidden) return;
  const active = document.activeElement;
  if (active && active.tagName === "SELECT") return;
  if (affinityOverlay.classList.contains("hidden")) {
    refreshAll();
  }
}, 3000);
