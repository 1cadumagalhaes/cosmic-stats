import QtQuick
import Quickshell
import qs.Commons
import qs.Commons as Commons
import qs.Ui
import "." as App
import "Model.js" as Model
import "components" as Components

// Manifest entry point. Renders the enabled bar modules in moduleOrder from
// the shared sampler snapshot, forwards the popup panel lifecycle so Omarchy
// summon/hide IPC works, and persists settings into shell.json.
BarWidget {
  id: root

  moduleName: "1cadumagalhaes.cosmic-stats"

  readonly property var service: App.Service
  readonly property string fontFamily: bar ? (bar.fontFamily ? bar.fontFamily : Style.font.family) : Style.font.family
  readonly property var snapshot: service ? service.snapshot : ({})
  readonly property bool hasSnapshot: service ? (service.ready && service.snapshot !== undefined) : false

  property string currentTab: "cpu"
  property var expandedSensors: ({})
  property var pendingSettings: ({})

  // ------------------------------------------------------- settings plumbing
  readonly property var savedEntry: Model.savedBarSettings(
    bar && bar.shell && bar.shell.barConfig ? bar.shell.barConfig : null,
    moduleName, locateSelf())
  readonly property var savedSettings: Model.withPending(savedEntry, pendingSettings)
  readonly property var liveSettings: savedSettings ? savedSettings : (settings ? settings : ({}))
  onSavedEntryChanged: pendingSettings = Model.prunePending(savedEntry, pendingSettings, Date.now())
  onSavedSettingsChanged: Qt.callLater(restoreSavedSettings)

  readonly property var visibleTabs: {
    var tabs = Model.enabledModules(liveSettings)
    tabs.push("settings")
    return tabs
  }
  readonly property var barModules: {
    var ids = Model.enabledModules(liveSettings)
    var out = []
    for (var i = 0; i < ids.length; i++) {
      out.push({ id: ids[i], style: Model.styleFor(liveSettings, ids[i]) })
    }
    return out
  }
  readonly property string colorMode: String(Model.setting(liveSettings, "colorMode"))
  readonly property string diskMiniMetric: Model.diskMiniMetric(liveSettings)
  readonly property bool showLabelOn: Model.flag(liveSettings, "showLabel")
  readonly property bool perCoreOn: Model.flag(liveSettings, "perCoreBars")
  readonly property bool highLoadOn: Model.flag(liveSettings, "highLoadAccent")
  readonly property real fallbackWidth: vertical ? root.barSize : Style.spaceReal(56)
  readonly property real fallbackHeight: vertical ? Style.spaceReal(24) : root.barSize

  function restoreSavedSettings() {
    if (savedSettings && JSON.stringify(settings) !== JSON.stringify(savedSettings)) {
      settings = savedSettings
    }
  }

  // Where this widget sits in shell.json, so writes touch only this entry.
  function locateSelf() {
    if (!bar || typeof bar.layoutEntries !== "function" || !Array.isArray(bar.moduleSlots)) return null
    var mine = null
    for (var i = 0; i < bar.moduleSlots.length; i++) {
      var slot = bar.moduleSlots[i]
      if (slot && slot.activeItem === root) { mine = slot; break }
    }
    if (!mine) return null
    var region = String(mine.region || "")
    var entries = bar.layoutEntries(region)
    var direct = entries.indexOf(mine.entry)
    if (direct !== -1) return { section: region, index: direct }
    var candidates = []
    for (var j = 0; j < entries.length; j++) {
      if (typeof bar.entryId === "function" && bar.entryId(entries[j]) === moduleName) candidates.push(j)
    }
    if (candidates.length === 1) return { section: region, index: candidates[0] }
    if (candidates.length === 0) return null
    var siblings = []
    for (var k = 0; k < bar.moduleSlots.length; k++) {
      var other = bar.moduleSlots[k]
      if (!other || other.region !== region || other.moduleName !== moduleName) continue
      if (typeof bar.sameWindow === "function" && typeof bar.slotWindow === "function"
          && !bar.sameWindow(bar.slotWindow(other), bar.slotWindow(mine))) continue
      siblings.push(other)
    }
    siblings.sort(function(a, b) { return root.vertical ? a.y - b.y : a.x - b.x })
    var ordinal = siblings.indexOf(mine)
    if (ordinal < 0 || ordinal >= candidates.length) return null
    return { section: region, index: candidates[ordinal] }
  }

  function persist(key, value) {
    var base = Model.withPending(savedSettings || settings, pendingSettings)
    if (!base) base = settings ? settings : {}
    var next = {}
    for (var k in base) next[k] = base[k]
    next[key] = value
    var pending = {}
    for (var p in pendingSettings) pending[p] = pendingSettings[p]
    pending[key] = { value: value, at: Date.now() }
    pendingSettings = pending
    settings = next
    if (!bar || !bar.shell) return
    var registry = bar.shell.pluginRegistry
    var where = locateSelf()
    if (registry && where && typeof registry.setBarWidget === "function") {
      var error = registry.setBarWidget(moduleName, key, value, { section: where.section, index: where.index })
      if (!error) return
      console.warn("1cadumagalhaes.cosmic-stats: per-instance setting failed, falling back:", error)
    }
    if (typeof bar.shell.updateEntryInline === "function") {
      var entry = { id: moduleName }
      for (var e in next) if (e !== "id") entry[e] = next[e]
      bar.shell.updateEntryInline(moduleName, entry)
    }
  }

  function setSetting(key, value) {
    persist(key, value)
    pushServiceSettings()
  }

  function pushServiceSettings() {
    if (!service) return
    service.setSettings(Model.samplerSet(liveSettings))
  }

  onLiveSettingsChanged: pushServiceSettings()

  // ------------------------------------------------------------- runtime ops
  function resetNetwork() {
    if (service) service.resetNetwork()
  }

  function toggleSensor(id) {
    var key = String(id || "")
    if (key === "") return
    var next = {}
    for (var k in expandedSensors) next[k] = expandedSensors[k]
    next[key] = !next[key]
    expandedSensors = next
  }

  // ------------------------------------------------------ panel lifecycle
  readonly property bool opened: panelLoader.item ? panelLoader.item.opened === true : false
  readonly property bool popoutSwitchClosing: panelLoader.item
    ? panelLoader.item.popoutSwitchClosing === true : false

  function open() { if (panelLoader.item) panelLoader.item.open() }
  function close() { if (panelLoader.item) panelLoader.item.close() }
  function toggle() { if (panelLoader.item) panelLoader.item.toggle() }
  function closeForPopoutSwitch() { if (panelLoader.item) panelLoader.item.closeForPopoutSwitch() }

  function injectPanel() {
    if (!panelLoader.item) return
    panelLoader.item.bar = root.bar
    panelLoader.item.anchorItem = root
    panelLoader.item.hostWidget = root
  }

  onBarChanged: injectPanel()

  function tabFor(id) {
    var tabs = visibleTabs
    if (tabs.indexOf(id) !== -1) return id
    return tabs.length > 0 ? tabs[0] : "settings"
  }

  function setCurrentTab(id) {
    var tab = tabFor(id)
    if (currentTab !== tab) currentTab = tab
  }

  function toggleModule(id) {
    var tab = tabFor(id)
    if (opened && currentTab === tab) { close(); return }
    if (currentTab !== tab) currentTab = tab
    if (!opened) open()
  }

  function toggleSettings() {
    if (opened && currentTab === "settings") { close(); return }
    if (currentTab !== "settings") currentTab = "settings"
    if (!opened) open()
  }

  onOpenedChanged: {
    if (!service) return
    if (opened) service.setPopupView(currentTab)
    else service.setPopupView("")
  }

  onCurrentTabChanged: {
    if (service && opened) service.setPopupView(currentTab)
  }

  onVisibleTabsChanged: {
    if (visibleTabs.length === 0) return
    if (visibleTabs.indexOf(currentTab) === -1) currentTab = visibleTabs[0]
  }

  Component.onCompleted: {
    if (visibleTabs.length > 0 && visibleTabs.indexOf(currentTab) === -1) {
      currentTab = visibleTabs[0]
    }
    pushServiceSettings()
    injectPanel()
  }

  implicitWidth: vertical
    ? Math.max(Style.spaceReal(24), root.barSize)
    : (root.barModules.length === 0 ? root.fallbackWidth : readouts.implicitWidth + Style.space(2))
  implicitHeight: vertical
    ? (root.barModules.length === 0 ? root.fallbackHeight : readouts.implicitHeight + Style.space(4))
    : root.barSize

  Grid {
    id: readouts
    visible: root.barModules.length > 0
    anchors.centerIn: parent
    columns: root.vertical ? 1 : Math.max(1, root.barModules.length)
    rows: root.vertical ? Math.max(1, root.barModules.length) : 1
    columnSpacing: 0
    rowSpacing: 0

    Repeater {
      model: root.barModules

      delegate: Components.BarModule {
        required property var modelData
        width: implicitWidth
        height: root.vertical ? implicitHeight : root.barSize
        bar: root.bar
        moduleId: modelData.id
        style: modelData.style
        snapshot: root.snapshot
        ready: root.hasSnapshot
        showLabel: root.showLabelOn
        perCoreBars: root.perCoreOn
        diskMiniMetric: root.diskMiniMetric
        colorMode: root.colorMode
        highLoadAccent: root.highLoadOn
        active: root.opened && root.currentTab === modelData.id
        onActivated: function(id) { root.toggleModule(id) }
      }
    }
  }

  // Keeps the entry reachable when every module is disabled: opens Settings.
  WidgetButton {
    id: fallbackButton
    visible: root.barModules.length === 0
    anchors.centerIn: parent
    bar: root.bar
    text: "STATS"
    labelVisible: true
    fixedWidth: root.fallbackWidth
    fixedHeight: root.fallbackHeight
    width: root.fallbackWidth
    height: root.fallbackHeight
    tooltipText: "Cosmic Stats · open settings"
    onPressed: function(button) {
      if (button === Qt.LeftButton) root.toggleSettings()
    }
  }

  Loader {
    id: panelLoader
    active: true
    source: Qt.resolvedUrl("Panel.qml")
    visible: false
    onLoaded: {
      root.injectPanel()
      Qt.callLater(root.injectPanel)
    }
  }
}
