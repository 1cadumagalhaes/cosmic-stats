import QtQuick
import QtQuick.Controls
import Quickshell
import qs.Commons
import qs.Commons as Commons
import qs.Ui
import "." as App
import "Model.js" as Model
import "components" as Components
import "panels" as Panels

// Popup details panel owned by BarWidget.qml. Hosts a KeyboardPanel anchored to
// the bar widget, with a tab strip for enabled modules + Settings.
Panel {
  id: root
  moduleName: "1cadumagalhaes.cosmic-stats"
  manageIpc: false

  property var anchorItem: null
  property var hostWidget: null

  readonly property var service: App.Service
  readonly property var liveSettings: hostWidget ? hostWidget.liveSettings : ({})
  readonly property var snapshot: hostWidget ? hostWidget.snapshot : ({})
  readonly property bool hasSnapshot: hostWidget ? hostWidget.hasSnapshot : false
  readonly property string currentTab: hostWidget ? hostWidget.currentTab : "cpu"
  readonly property var visibleTabs: hostWidget ? hostWidget.visibleTabs : ["settings"]
  readonly property color foreground: Commons.Color.popups.text
  readonly property string fontFamily: Style.font.family
  readonly property string monoFamily: "monospace"
  readonly property string colorMode: String(Model.setting(liveSettings, "colorMode"))
  readonly property int topLimit: Model.intSetting(liveSettings, "popupTopProcesses", 1, 20)
  readonly property string samplerError: service ? String(service.samplerError || "") : ""
  readonly property bool samplerMissing: service ? service.missing === true : false

  function selectTab(id) {
    if (hostWidget) hostWidget.setCurrentTab(id)
  }

  function cycleTab(direction) {
    var tabs = visibleTabs
    if (!tabs || tabs.length === 0) return
    var index = tabs.indexOf(currentTab)
    if (index < 0) index = 0
    index = (index + direction + tabs.length) % tabs.length
    selectTab(tabs[index])
  }

  KeyboardPanel {
    id: panel
    anchorItem: root.anchorItem
    owner: root.hostWidget || root
    bar: root.bar
    open: root.opened
    focusTarget: keyCatcher
    contentWidth: panel.fittedContentWidth(Style.spaceReal(360))
    contentHeight: panel.fittedContentHeight(
      tabStrip.height + Style.space(8) + pageHost.implicitHeight + Style.space(12),
      Style.spaceReal(620))

    PanelKeyCatcher {
      id: keyCatcher
      anchors.fill: parent
      onCloseRequested: root.close()
      onTabRequested: function(direction) { root.cycleTab(direction) }

      Column {
        id: layout
        anchors.fill: parent
        spacing: Style.space(8)

        Components.Tabs {
          id: tabStrip
          width: parent.width
          tabs: root.visibleTabs
          current: root.currentTab
          foreground: root.foreground
          fontFamily: root.fontFamily
          onActivated: function(id) { root.selectTab(id) }
        }

        ScrollView {
          id: scroll
          width: parent.width
          height: Math.max(1, parent.height - tabStrip.height - layout.spacing)
          clip: true
          contentWidth: availableWidth
          ScrollBar.horizontal.policy: ScrollBar.AlwaysOff

          Column {
            id: pageHost
            width: scroll.availableWidth
            spacing: Style.space(8)

            Components.Card {
              id: missingCard
              visible: !root.hasSnapshot
              foreground: root.foreground

              Components.SectionTitle {
                text: root.samplerMissing || root.samplerError !== ""
                  ? "Sampler not running" : "Starting sampler"
                foreground: root.foreground
                fontFamily: root.fontFamily
              }

              Text {
                width: parent.width
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                text: root.samplerMissing
                  ? "The cosmic-stats-sampler helper binary was not found (or is not executable)."
                  : (root.samplerError !== ""
                    ? root.samplerError
                    : "Cosmic Stats needs the Rust sampler helper to collect metrics and format readouts.")
                color: Util.alpha(root.foreground, 0.62)
                font.family: root.fontFamily
                font.pixelSize: Style.font.bodySmall
                renderType: Text.NativeRendering
              }

              Text {
                width: parent.width
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                text: "Build and install the sampler from the cosmic-stats checkout:"
                color: root.foreground
                font.family: root.fontFamily
                font.pixelSize: Style.font.caption
                font.bold: true
                renderType: Text.NativeRendering
              }

              Text {
                width: parent.width
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                text: "cargo build --release --bin cosmic-stats-sampler\n"
                  + "mkdir -p omarchy/bin && cp target/release/cosmic-stats-sampler omarchy/bin/"
                color: root.foreground
                font.family: root.monoFamily
                font.pixelSize: Style.font.caption
                renderType: Text.NativeRendering
              }

              Text {
                width: parent.width
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                text: "Resolution order: omarchy/bin/ in the plugin folder, then ~/.local/bin/, then PATH. Retrying automatically with backoff."
                color: Util.alpha(root.foreground, 0.62)
                font.family: root.fontFamily
                font.pixelSize: Style.font.caption
                renderType: Text.NativeRendering
              }
            }

            Loader {
              id: pageLoader
              visible: root.hasSnapshot
              width: parent.width
              sourceComponent: {
                switch (root.currentTab) {
                  case "ram": return ramPage
                  case "gpu": return gpuPage
                  case "disk": return diskPage
                  case "network": return networkPage
                  case "sensors": return sensorsPage
                  case "settings": return settingsPage
                  case "cpu": return cpuPage
                  default: return cpuPage
                }
              }
            }
          }
        }
      }
    }
  }

  Component {
    id: cpuPage
    Panels.CpuPage {
      width: pageHost.width
      snapshot: root.snapshot
      settings: root.liveSettings
      hostWidget: root.hostWidget
      colorMode: root.colorMode
      foreground: root.foreground
      fontFamily: root.fontFamily
      monoFamily: root.monoFamily
      topLimit: root.topLimit
    }
  }

  Component {
    id: ramPage
    Panels.RamPage {
      width: pageHost.width
      snapshot: root.snapshot
      settings: root.liveSettings
      hostWidget: root.hostWidget
      colorMode: root.colorMode
      foreground: root.foreground
      fontFamily: root.fontFamily
      monoFamily: root.monoFamily
      topLimit: root.topLimit
    }
  }

  Component {
    id: gpuPage
    Panels.GpuPage {
      width: pageHost.width
      snapshot: root.snapshot
      settings: root.liveSettings
      hostWidget: root.hostWidget
      colorMode: root.colorMode
      foreground: root.foreground
      fontFamily: root.fontFamily
      monoFamily: root.monoFamily
    }
  }

  Component {
    id: diskPage
    Panels.DiskPage {
      width: pageHost.width
      snapshot: root.snapshot
      settings: root.liveSettings
      hostWidget: root.hostWidget
      colorMode: root.colorMode
      foreground: root.foreground
      fontFamily: root.fontFamily
      monoFamily: root.monoFamily
      topLimit: root.topLimit
    }
  }

  Component {
    id: networkPage
    Panels.NetworkPage {
      width: pageHost.width
      snapshot: root.snapshot
      settings: root.liveSettings
      hostWidget: root.hostWidget
      colorMode: root.colorMode
      foreground: root.foreground
      fontFamily: root.fontFamily
      monoFamily: root.monoFamily
    }
  }

  Component {
    id: sensorsPage
    Panels.SensorsPage {
      width: pageHost.width
      snapshot: root.snapshot
      settings: root.liveSettings
      hostWidget: root.hostWidget
      colorMode: root.colorMode
      foreground: root.foreground
      fontFamily: root.fontFamily
      monoFamily: root.monoFamily
    }
  }

  Component {
    id: settingsPage
    Panels.SettingsPage {
      width: pageHost.width
      snapshot: root.snapshot
      settings: root.liveSettings
      hostWidget: root.hostWidget
      colorMode: root.colorMode
      foreground: root.foreground
      fontFamily: root.fontFamily
      monoFamily: root.monoFamily
      topLimit: root.topLimit
    }
  }
}
