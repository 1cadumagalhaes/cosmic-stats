.pragma library

// Pure configuration, color and layout helpers for the Cosmic Stats Omarchy
// plugin. No telemetry parsing and no number/unit formatting: every displayed
// measurement comes preformatted from the Rust sampler (see CONTRACT.md).

var MODULES = [
  { id: "cpu",     tab: "CPU",  short: "CPU", label: "CPU" },
  { id: "ram",     tab: "RAM",  short: "RAM", label: "RAM" },
  { id: "gpu",     tab: "GPU",  short: "GPU", label: "GPU" },
  { id: "disk",    tab: "Disk", short: "SSD", label: "Disk" },
  { id: "network", tab: "Net",  short: "NET", label: "Network" },
  { id: "sensors", tab: "Sens", short: "TMP", label: "Sensors" }
]

var MODULE_IDS = ["cpu", "ram", "gpu", "disk", "network", "sensors"]

var SETTINGS = {
  moduleOrder: "cpu,ram,gpu,disk,network,sensors",
  enabled: "cpu,ram,gpu,disk",
  cpuStyle: "Mini",
  ramStyle: "Mini",
  gpuStyle: "Mini",
  diskStyle: "Mini",
  networkStyle: "IoTwoRow",
  sensorsStyle: "Mini",
  showLabel: true,
  perCoreBars: true,
  diskMiniMetric: "Usage",
  colorMode: "Monochrome",
  highLoadAccent: true,
  updateIntervalSecs: 1,
  selectedNetworkIface: "",
  selectedDiskDevice: "",
  popupTopProcesses: 8
}

var STYLE_LABELS = {
  Mini: "Mini",
  MiniChart: "Mini chart",
  LineChart: "Line",
  BarChart: "Bars",
  IoTwoRow: "I/O"
}

var STYLES = {
  cpu: ["Mini", "MiniChart", "LineChart", "BarChart"],
  ram: ["Mini", "MiniChart", "LineChart", "BarChart"],
  gpu: ["Mini", "MiniChart", "LineChart", "BarChart"],
  disk: ["Mini", "IoTwoRow", "MiniChart", "LineChart", "BarChart"],
  network: ["IoTwoRow", "Mini", "MiniChart", "LineChart"],
  sensors: ["Mini", "LineChart"]
}

var COLOR_MODES = ["Monochrome", "Utilization", "Colored"]
var DISK_MINI_METRICS = ["Usage", "Throughput"]
var INTERVAL_STOPS = [1, 2, 3, 5, 10]

var OK_COLOR = "#22C55E"
var WARN_COLOR = "#F59E0B"
var DANGER_COLOR = "#EF4444"

// ------------------------------------------------------------------ helpers

function obj(value) {
  return value && typeof value === "object" ? value : {}
}

function list(value) {
  return Array.isArray(value) ? value : []
}

function num(value, fallback) {
  var n = Number(value)
  return isFinite(n) ? n : (fallback === undefined ? 0 : fallback)
}

// Read a preformatted display string (`text` maps from the sampler).
function textOf(container, key, fallback) {
  var t = container && container.text
  if (t && t[key] !== undefined && t[key] !== null && t[key] !== "") return String(t[key])
  return fallback === undefined ? "--" : fallback
}

function pctOf(part, total) {
  var t = Number(total)
  var p = Number(part)
  if (!isFinite(t) || t <= 0 || !isFinite(p)) return 0
  return Math.max(0, Math.min(100, (p / t) * 100))
}

function setting(settings, key) {
  var value = settings ? settings[key] : undefined
  return value === undefined || value === null ? SETTINGS[key] : value
}

function flag(settings, key) {
  var value = setting(settings, key)
  if (typeof value === "boolean") return value
  var s = String(value === undefined || value === null ? "" : value).trim().toLowerCase()
  if (s === "true" || s === "1" || s === "yes" || s === "on") return true
  if (s === "false" || s === "0" || s === "no" || s === "off") return false
  return SETTINGS[key] === true
}

function intSetting(settings, key, min, max) {
  var n = Math.round(Number(setting(settings, key)))
  if (!isFinite(n)) n = Number(SETTINGS[key])
  if (min !== undefined && n < min) n = min
  if (max !== undefined && n > max) n = max
  return n
}

function parseList(raw) {
  var text = Array.isArray(raw) ? raw.join(",") : String(raw === undefined || raw === null ? "" : raw)
  var parts = text.split(/[\s,;]+/)
  var out = []
  for (var i = 0; i < parts.length; i++) {
    var token = parts[i].trim().toLowerCase()
    if (token && out.indexOf(token) === -1) out.push(token)
  }
  return out
}

function moduleDef(id) {
  var key = String(id || "")
  for (var i = 0; i < MODULES.length; i++) if (MODULES[i].id === key) return MODULES[i]
  return MODULES[0]
}

function isModule(id) {
  return MODULE_IDS.indexOf(String(id || "")) !== -1
}

// Full six-module order; unknown/duplicate entries dropped, missing modules
// appended canonically (same repair as Config::normalize).
function parseOrder(raw) {
  var tokens = parseList(raw)
  var order = []
  for (var i = 0; i < tokens.length; i++) {
    if (isModule(tokens[i]) && order.indexOf(tokens[i]) === -1) order.push(tokens[i])
  }
  for (var j = 0; j < MODULE_IDS.length; j++) {
    if (order.indexOf(MODULE_IDS[j]) === -1) order.push(MODULE_IDS[j])
  }
  return order
}

function moduleOrder(settings) {
  var raw = settings && settings.moduleOrder !== undefined && settings.moduleOrder !== null
    ? settings.moduleOrder : SETTINGS.moduleOrder
  return parseOrder(raw)
}

function parseEnabled(raw) {
  var tokens = parseList(raw)
  var out = []
  for (var i = 0; i < tokens.length; i++) {
    if (isModule(tokens[i]) && out.indexOf(tokens[i]) === -1) out.push(tokens[i])
  }
  return out
}

function enabledModules(settings) {
  var raw = settings && settings.enabled !== undefined && settings.enabled !== null
    ? settings.enabled : SETTINGS.enabled
  var enabled = parseEnabled(raw)
  var order = moduleOrder(settings)
  var out = []
  for (var i = 0; i < order.length; i++) {
    if (enabled.indexOf(order[i]) !== -1) out.push(order[i])
  }
  return out
}

function isEnabled(settings, id) {
  var raw = setting(settings, "enabled")
  return parseEnabled(raw).indexOf(String(id || "")) !== -1
}

function setModuleEnabled(settings, id, enabled) {
  var current = parseEnabled(setting(settings, "enabled"))
  var at = current.indexOf(id)
  if (enabled && at === -1) current.push(id)
  if (!enabled && at !== -1) current.splice(at, 1)
  var order = moduleOrder(settings)
  var out = []
  for (var i = 0; i < order.length; i++) {
    if (current.indexOf(order[i]) !== -1) out.push(order[i])
  }
  for (var j = 0; j < current.length; j++) {
    if (out.indexOf(current[j]) === -1) out.push(current[j])
  }
  return out.join(",")
}

function moveModule(settings, id, delta) {
  var order = moduleOrder(settings)
  var index = order.indexOf(id)
  if (index === -1) return order.join(",")
  var next = index + delta
  if (next < 0 || next >= order.length) return order.join(",")
  var tmp = order[index]
  order[index] = order[next]
  order[next] = tmp
  return order.join(",")
}

function styleKey(module) {
  return String(module || "") + "Style"
}

function supportedStyles(module) {
  return STYLES[String(module || "")] || ["Mini"]
}

function styleFor(settings, module) {
  var supported = supportedStyles(module)
  var raw = String(setting(settings, styleKey(module)))
  return supported.indexOf(raw) === -1 ? supported[0] : raw
}

function styleLabel(style) {
  return STYLE_LABELS[style] || String(style || "")
}

function diskMiniMetric(settings) {
  var raw = String(setting(settings, "diskMiniMetric"))
  return DISK_MINI_METRICS.indexOf(raw) === -1 ? "Usage" : raw
}

// shell.json settings -> sampler `set` fields (see CONTRACT.md mapping table).
function samplerSet(settings) {
  return {
    intervalSecs: intSetting(settings, "updateIntervalSecs", 1, 10),
    topProcesses: intSetting(settings, "popupTopProcesses", 1, 20),
    networkIface: String(setting(settings, "selectedNetworkIface") || ""),
    diskDevice: String(setting(settings, "selectedDiskDevice") || ""),
    sensorsEnabled: isEnabled(settings, "sensors"),
    diskMiniMetric: diskMiniMetric(settings)
  }
}

// ------------------------------------------------------------------- colors

// theme.rs UiPalette rules: monochrome fg with optional high-load accent,
// utilization ramp, or fixed semantic hues.
function semanticModuleColor(module) {
  switch (String(module || "")) {
    case "cpu": return "#38BDF8"
    case "ram": return "#A78BFA"
    case "gpu": return "#34D399"
    case "disk": return "#F59E0B"
    case "network": return "#60A5FA"
    case "sensors": return "#FB7185"
  }
  return "#38BDF8"
}

function semanticSecondaryColor(module) {
  switch (String(module || "")) {
    case "cpu":
    case "gpu":
    case "sensors":
      return "#F87171"
  }
  return "#FB923C"
}

function clampPct(pct) {
  var n = Number(pct)
  if (!isFinite(n)) return 0
  return Math.max(0, Math.min(100, n))
}

function moduleColor(module, pct, colorMode, highLoadAccent, foreground) {
  var p = clampPct(pct)
  var mode = String(colorMode || "Monochrome")
  if (mode === "Utilization") {
    if (p >= 80) return DANGER_COLOR
    if (p >= 60) return WARN_COLOR
    return "#3B82F6"
  }
  if (mode === "Colored") return semanticModuleColor(module)
  if (highLoadAccent) {
    if (p >= 95) return DANGER_COLOR
    if (p >= 85) return WARN_COLOR
  }
  return foreground
}

function secondarySeriesColor(module, colorMode, mutedForeground) {
  if (String(colorMode || "Monochrome") === "Monochrome") return mutedForeground
  return semanticSecondaryColor(module)
}

function popupPrimaryColor(module, pct, colorMode, foreground) {
  if (String(colorMode || "Monochrome") === "Utilization") {
    return moduleColor(module, pct, "Utilization", false, foreground)
  }
  return semanticModuleColor(module)
}

function popupSecondaryColor(module) {
  return semanticSecondaryColor(module)
}

// --------------------------------------------------------------- data lists

// Sorted/sliced copy for the process tables (presentation order only).
function topProcesses(processes, key, limit) {
  var listIn = list(processes).slice()
  listIn.sort(function(a, b) {
    return num(b ? b[key] : 0) - num(a ? a[key] : 0)
  })
  var max = Math.max(1, intValue(limit, 1))
  return listIn.slice(0, max)
}

function intValue(value, fallback) {
  var n = Math.round(Number(value))
  return isFinite(n) && n > 0 ? n : fallback
}

function topIoProcesses(processes, limit) {
  var listIn = list(processes).slice()
  listIn.sort(function(a, b) {
    var ta = num(a && a.readBps) + num(a && a.writeBps)
    var tb = num(b && b.readBps) + num(b && b.writeBps)
    return tb - ta
  })
  return listIn.slice(0, Math.max(1, intValue(limit, 1)))
}

function sensorGroups(readings) {
  var groups = { temps: [], fans: [], power: [], voltage: [], other: [] }
  var source = list(readings)
  for (var i = 0; i < source.length; i++) {
    var r = source[i]
    if (!r) continue
    switch (String(r.kind || "")) {
      case "CpuTemp":
      case "GpuTemp":
      case "DiskTemp":
        groups.temps.push(r)
        break
      case "Fan":
        groups.fans.push(r)
        break
      case "Power":
        groups.power.push(r)
        break
      case "Voltage":
        groups.voltage.push(r)
        break
      default:
        groups.other.push(r)
        break
    }
  }
  return groups
}

// NVML and DRM report fan speed as a percentage; their charts scale to 100.
function sensorIsPercentFan(reading) {
  if (!reading || String(reading.kind || "") !== "Fan") return false
  var id = String(reading.id || "")
  return id.indexOf("nvml:") === 0 || id.indexOf("drm:") === 0
}

// ------------------------------------------------------- settings persistence

function withPending(saved, pending) {
  if (!saved) return null
  var out = {}
  for (var key in saved) out[key] = saved[key]
  for (var p in pending) out[p] = pending[p].value
  return out
}

// Pending writes clear once shell.json shows them, or after 10 s if the shell
// overrode them.
function prunePending(saved, pending, now) {
  var out = {}
  for (var key in pending) {
    var entry = pending[key]
    if (saved && JSON.stringify(saved[key]) === JSON.stringify(entry.value)) continue
    if (now - entry.at > 10000) continue
    out[key] = entry
  }
  return out
}

// Authoritative inline entry from shell.json. Without a location, only a
// unique entry can be identified.
function savedBarSettings(barConfig, id, location) {
  var layout = barConfig && barConfig.layout
  if (!layout) return null
  var entry = null
  if (location) {
    var entries = layout[location.section]
    entry = Array.isArray(entries) ? entries[location.index] : null
    if (!entry || entry.id !== id) return null
  } else {
    var sections = ["left", "center", "right"]
    for (var s = 0; s < sections.length; s++) {
      var listIn = layout[sections[s]]
      if (!Array.isArray(listIn)) continue
      for (var i = 0; i < listIn.length; i++) {
        if (!listIn[i] || listIn[i].id !== id) continue
        if (entry) return null
        entry = listIn[i]
      }
    }
  }
  if (!entry) return null
  var out = {}
  for (var key in entry) if (key !== "id") out[key] = entry[key]
  return out
}
