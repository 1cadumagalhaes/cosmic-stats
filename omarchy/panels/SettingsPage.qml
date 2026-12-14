import QtQuick
import qs.Commons
import qs.Commons as Commons
import "../Model.js" as Model
import "../components" as Components

Column {
  id: page

  property var snapshot: ({})
  property var settings: ({})
  property var hostWidget: null
  property string colorMode: "Monochrome"
  property color foreground: Commons.Color.popups.text
  property string fontFamily: Style.font.family
  property string monoFamily: "monospace"
  property int topLimit: 8

  readonly property color fg: foreground
  readonly property color muted: Util.alpha(foreground, 0.62)
  readonly property color accent: Commons.Color.accent
  readonly property int intervalSecs: Model.intSetting(settings, "updateIntervalSecs", 1, 10)
  readonly property string modeValue: String(Model.setting(settings, "colorMode"))
  readonly property bool accentOn: Model.flag(settings, "highLoadAccent")
  readonly property bool showLabelOn: Model.flag(settings, "showLabel")
  readonly property bool perCoreOn: Model.flag(settings, "perCoreBars")
  readonly property string diskMetric: Model.diskMiniMetric(settings)
  readonly property int topCount: Model.intSetting(settings, "popupTopProcesses", 1, 20)
  readonly property var moduleOrder: Model.moduleOrder(settings)
  readonly property string networkIface: String(Model.setting(settings, "selectedNetworkIface") || "")
  readonly property string diskDevice: String(Model.setting(settings, "selectedDiskDevice") || "")
  readonly property var networkInterfaces: Model.list(snapshot && snapshot.network ? snapshot.network.interfaces : [])
  readonly property var diskOptions: {
    var out = [{ value: "", label: "Auto" }]
    var disk = snapshot && snapshot.disk ? snapshot.disk : {}
    var devices = Model.list(disk.devices)
    for (var i = 0; i < devices.length; i++) {
      var name = devices[i] && devices[i].name ? String(devices[i].name) : ""
      if (name !== "" && hasOption(out, name) === false) out.push({ value: name, label: name })
    }
    var mounts = Model.list(disk.mounts)
    for (var j = 0; j < mounts.length; j++) {
      var mountPoint = mounts[j] && mounts[j].mountPoint ? String(mounts[j].mountPoint) : ""
      if (mountPoint !== "" && hasOption(out, mountPoint) === false) {
        out.push({ value: mountPoint, label: mountPoint })
      }
    }
    return out
  }
  readonly property string samplerStatus: {
    var service = page.hostWidget ? page.hostWidget.service : null
    if (!service) return "Sampler status unavailable"
    if (service.missing) return "Sampler binary not found"
    if (service.ready) return "Sampler running"
    return service.samplerError ? String(service.samplerError) : "Sampler starting…"
  }

  spacing: Style.space(8)

  function hasOption(options, value) {
    for (var i = 0; i < options.length; i++) {
      if (options[i].value === value) return true
    }
    return false
  }

  function setSetting(key, value) {
    if (page.hostWidget) page.hostWidget.setSetting(key, value)
  }

  function moduleAccent(module) {
    return Model.popupPrimaryColor(module, 50, page.colorMode, page.foreground)
  }

  // ------------------------------------------------------------ general card
  Components.Card {
    foreground: page.fg

    Components.SectionTitle {
      text: "General"
      foreground: page.fg
      fontFamily: page.fontFamily
    }

    Item {
      width: parent.width
      height: Math.max(intervalLabel.implicitHeight, intervalPills.implicitHeight)

      Text {
        id: intervalLabel
        anchors.left: parent.left
        anchors.verticalCenter: parent.verticalCenter
        textFormat: Text.PlainText
        text: "Update interval"
        color: page.fg
        font.family: page.fontFamily
        font.pixelSize: Style.font.bodySmall
        renderType: Text.NativeRendering
      }

      Row {
        id: intervalPills
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        spacing: Style.space(4)

        Repeater {
          model: Model.INTERVAL_STOPS

          delegate: Components.PillButton {
            required property int modelData
            text: String(modelData) + "s"
            mono: true
            foreground: page.fg
            accent: page.accent
            monoFamily: page.monoFamily
            selected: page.intervalSecs === modelData
            onClicked: page.setSetting("updateIntervalSecs", modelData)
          }
        }
      }
    }

    Column {
      width: parent.width
      spacing: Style.space(4)

      Text {
        textFormat: Text.PlainText
        text: "Color mode"
        color: page.fg
        font.family: page.fontFamily
        font.pixelSize: Style.font.bodySmall
        renderType: Text.NativeRendering
      }

      Flow {
        width: parent.width
        spacing: Style.space(4)

        Repeater {
          model: Model.COLOR_MODES

          delegate: Components.PillButton {
            required property string modelData
            text: modelData
            foreground: page.fg
            accent: page.accent
            fontFamily: page.fontFamily
            selected: page.modeValue === modelData
            onClicked: page.setSetting("colorMode", modelData)
          }
        }
      }
    }

    Item {
      width: parent.width
      height: Math.max(accentTexts.implicitHeight, accentToggle.implicitHeight)

      Column {
        id: accentTexts
        anchors.left: parent.left
        anchors.right: accentToggle.left
        anchors.rightMargin: Style.space(8)
        anchors.verticalCenter: parent.verticalCenter
        spacing: 1

        Text {
          textFormat: Text.PlainText
          text: "High-load accent"
          color: page.fg
          font.family: page.fontFamily
          font.pixelSize: Style.font.bodySmall
          renderType: Text.NativeRendering
        }

        Text {
          width: parent.width
          textFormat: Text.PlainText
          text: "Warn color above 85% in monochrome"
          color: page.muted
          font.family: page.fontFamily
          font.pixelSize: Style.font.caption
          elide: Text.ElideRight
          renderType: Text.NativeRendering
        }
      }

      Components.Toggle {
        id: accentToggle
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        checked: page.accentOn
        foreground: page.fg
        accent: page.accent
        onToggled: function(value) { page.setSetting("highLoadAccent", value) }
      }
    }

    Item {
      width: parent.width
      height: Math.max(labelText.implicitHeight, showLabelToggle.implicitHeight)

      Text {
        id: labelText
        anchors.left: parent.left
        anchors.right: showLabelToggle.left
        anchors.rightMargin: Style.space(8)
        anchors.verticalCenter: parent.verticalCenter
        textFormat: Text.PlainText
        text: "Show module labels"
        color: page.fg
        font.family: page.fontFamily
        font.pixelSize: Style.font.bodySmall
        elide: Text.ElideRight
        renderType: Text.NativeRendering
      }

      Components.Toggle {
        id: showLabelToggle
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        checked: page.showLabelOn
        foreground: page.fg
        accent: page.accent
        onToggled: function(value) { page.setSetting("showLabel", value) }
      }
    }

    Item {
      width: parent.width
      height: Math.max(perCoreText.implicitHeight, perCoreToggle.implicitHeight)

      Text {
        id: perCoreText
        anchors.left: parent.left
        anchors.right: perCoreToggle.left
        anchors.rightMargin: Style.space(8)
        anchors.verticalCenter: parent.verticalCenter
        textFormat: Text.PlainText
        text: "Per-core CPU bars"
        color: page.fg
        font.family: page.fontFamily
        font.pixelSize: Style.font.bodySmall
        elide: Text.ElideRight
        renderType: Text.NativeRendering
      }

      Components.Toggle {
        id: perCoreToggle
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        checked: page.perCoreOn
        foreground: page.fg
        accent: page.accent
        onToggled: function(value) { page.setSetting("perCoreBars", value) }
      }
    }

    Column {
      width: parent.width
      spacing: Style.space(4)

      Text {
        textFormat: Text.PlainText
        text: "Disk Mini shows"
        color: page.fg
        font.family: page.fontFamily
        font.pixelSize: Style.font.bodySmall
        renderType: Text.NativeRendering
      }

      Flow {
        width: parent.width
        spacing: Style.space(4)

        Repeater {
          model: Model.DISK_MINI_METRICS

          delegate: Components.PillButton {
            required property string modelData
            text: modelData
            foreground: page.fg
            accent: page.accent
            fontFamily: page.fontFamily
            selected: page.diskMetric === modelData
            onClicked: page.setSetting("diskMiniMetric", modelData)
          }
        }
      }
    }

    Item {
      width: parent.width
      height: Math.max(topLabel.implicitHeight, topStepper.implicitHeight)

      Text {
        id: topLabel
        anchors.left: parent.left
        anchors.right: topStepper.left
        anchors.rightMargin: Style.space(8)
        anchors.verticalCenter: parent.verticalCenter
        textFormat: Text.PlainText
        text: "Popup top processes"
        color: page.fg
        font.family: page.fontFamily
        font.pixelSize: Style.font.bodySmall
        elide: Text.ElideRight
        renderType: Text.NativeRendering
      }

      Row {
        id: topStepper
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        spacing: Style.space(4)

        Components.PillButton {
          text: "−"
          mono: true
          foreground: page.fg
          accent: page.accent
          monoFamily: page.monoFamily
          enabled: page.topCount > 1
          onClicked: page.setSetting("popupTopProcesses", Math.max(1, page.topCount - 1))
        }

        Text {
          anchors.verticalCenter: parent.verticalCenter
          width: Style.spaceReal(24)
          horizontalAlignment: Text.AlignHCenter
          textFormat: Text.PlainText
          text: String(page.topCount)
          color: page.fg
          font.family: page.monoFamily
          font.pixelSize: Style.font.bodySmall
          renderType: Text.NativeRendering
        }

        Components.PillButton {
          text: "+"
          mono: true
          foreground: page.fg
          accent: page.accent
          monoFamily: page.monoFamily
          enabled: page.topCount < 20
          onClicked: page.setSetting("popupTopProcesses", Math.min(20, page.topCount + 1))
        }
      }
    }
  }

  // ------------------------------------------------------------ panel modules
  Components.SectionTitle {
    text: "Panel Modules"
    foreground: page.fg
    fontFamily: page.fontFamily
  }

  Repeater {
    model: page.moduleOrder

    delegate: Components.Card {
      id: moduleCard
      required property string modelData
      readonly property string moduleId: modelData
      readonly property string moduleLabel: Model.moduleDef(moduleId).label
      readonly property bool enabled: Model.isEnabled(page.settings, moduleId)
      readonly property string style: Model.styleFor(page.settings, moduleId)
      readonly property int moduleIndex: page.moduleOrder.indexOf(moduleId)

      foreground: page.fg

      Item {
        width: parent.width
        height: Math.max(moduleToggle.implicitHeight, orderButtons.implicitHeight, moduleLabelText.implicitHeight)

        Components.Toggle {
          id: moduleToggle
          anchors.left: parent.left
          anchors.verticalCenter: parent.verticalCenter
          checked: moduleCard.enabled
          foreground: page.fg
          accent: page.moduleAccent(moduleCard.moduleId)
          onToggled: function(value) {
            page.setSetting("enabled", Model.setModuleEnabled(page.settings, moduleCard.moduleId, value))
          }
        }

        Text {
          id: moduleLabelText
          anchors.left: moduleToggle.right
          anchors.leftMargin: Style.space(8)
          anchors.right: orderButtons.left
          anchors.rightMargin: Style.space(6)
          anchors.verticalCenter: parent.verticalCenter
          textFormat: Text.PlainText
          text: moduleCard.moduleLabel
          color: page.fg
          font.family: page.fontFamily
          font.pixelSize: Style.font.body
          elide: Text.ElideRight
          renderType: Text.NativeRendering
        }

        Row {
          id: orderButtons
          anchors.right: parent.right
          anchors.verticalCenter: parent.verticalCenter
          spacing: Style.space(3)

          Components.PillButton {
            text: "↑"
            mono: true
            foreground: page.fg
            accent: page.moduleAccent(moduleCard.moduleId)
            monoFamily: page.monoFamily
            enabled: moduleCard.moduleIndex > 0
            onClicked: page.setSetting("moduleOrder",
              Model.moveModule(page.settings, moduleCard.moduleId, -1))
          }

          Components.PillButton {
            text: "↓"
            mono: true
            foreground: page.fg
            accent: page.moduleAccent(moduleCard.moduleId)
            monoFamily: page.monoFamily
            enabled: moduleCard.moduleIndex < page.moduleOrder.length - 1
            onClicked: page.setSetting("moduleOrder",
              Model.moveModule(page.settings, moduleCard.moduleId, 1))
          }
        }
      }

      Flow {
        visible: moduleCard.enabled
        width: parent.width
        spacing: Style.space(4)

        Repeater {
          model: Model.supportedStyles(moduleCard.moduleId)

          delegate: Components.PillButton {
            required property string modelData
            text: Model.styleLabel(modelData)
            foreground: page.fg
            accent: page.moduleAccent(moduleCard.moduleId)
            fontFamily: page.fontFamily
            fontSize: Style.font.caption
            selected: moduleCard.style === modelData
            onClicked: page.setSetting(Model.styleKey(moduleCard.moduleId), modelData)
          }
        }
      }

      Item {
        visible: moduleCard.enabled && moduleCard.moduleId === "cpu" && moduleCard.style === "BarChart"
        width: parent.width
        height: Math.max(modulePerCoreLabel.implicitHeight, modulePerCoreToggle.implicitHeight)

        Text {
          id: modulePerCoreLabel
          anchors.left: parent.left
          anchors.right: modulePerCoreToggle.left
          anchors.rightMargin: Style.space(8)
          anchors.verticalCenter: parent.verticalCenter
          textFormat: Text.PlainText
          text: "Per-core bars"
          color: page.muted
          font.family: page.fontFamily
          font.pixelSize: Style.font.bodySmall
          renderType: Text.NativeRendering
        }

        Components.Toggle {
          id: modulePerCoreToggle
          anchors.right: parent.right
          anchors.verticalCenter: parent.verticalCenter
          checked: page.perCoreOn
          foreground: page.fg
          accent: page.moduleAccent(moduleCard.moduleId)
          onToggled: function(value) { page.setSetting("perCoreBars", value) }
        }
      }

      Item {
        visible: moduleCard.enabled && moduleCard.moduleId === "disk" && moduleCard.style === "Mini"
        width: parent.width
        height: Math.max(diskMetricLabel.implicitHeight, diskMetricPills.implicitHeight)

        Text {
          id: diskMetricLabel
          anchors.left: parent.left
          anchors.verticalCenter: parent.verticalCenter
          textFormat: Text.PlainText
          text: "Mini metric"
          color: page.muted
          font.family: page.fontFamily
          font.pixelSize: Style.font.bodySmall
          renderType: Text.NativeRendering
        }

        Row {
          id: diskMetricPills
          anchors.right: parent.right
          anchors.verticalCenter: parent.verticalCenter
          spacing: Style.space(4)

          Repeater {
            model: Model.DISK_MINI_METRICS

            delegate: Components.PillButton {
              required property string modelData
              text: modelData
              foreground: page.fg
              accent: page.moduleAccent("disk")
              fontFamily: page.fontFamily
              fontSize: Style.font.caption
              selected: page.diskMetric === modelData
              onClicked: page.setSetting("diskMiniMetric", modelData)
            }
          }
        }
      }
    }
  }

  // ---------------------------------------------------------- network card
  Components.Card {
    foreground: page.fg

    Components.SectionTitle {
      text: "Network"
      foreground: page.fg
      fontFamily: page.fontFamily
    }

    Text {
      textFormat: Text.PlainText
      text: "Interface (Auto follows the default route)"
      color: page.muted
      font.family: page.fontFamily
      font.pixelSize: Style.font.caption
      renderType: Text.NativeRendering
    }

    Flow {
      width: parent.width
      spacing: Style.space(4)

      Components.PillButton {
        text: "Auto"
        mono: true
        foreground: page.fg
        accent: page.accent
        monoFamily: page.monoFamily
        selected: page.networkIface === ""
        onClicked: page.setSetting("selectedNetworkIface", "")
      }

      Repeater {
        model: page.networkInterfaces

        delegate: Components.PillButton {
          required property var modelData
          readonly property string ifaceName: modelData && modelData.name ? String(modelData.name) : ""
          text: ifaceName
          mono: true
          foreground: page.fg
          accent: page.accent
          monoFamily: page.monoFamily
          selected: page.networkIface === ifaceName
          onClicked: page.setSetting("selectedNetworkIface", ifaceName)
        }
      }
    }

    Components.PillButton {
      text: "Reset network session"
      foreground: page.fg
      accent: page.accent
      fontFamily: page.fontFamily
      onClicked: if (page.hostWidget) page.hostWidget.resetNetwork()
    }
  }

  // -------------------------------------------------------- disk device card
  Components.Card {
    foreground: page.fg

    Components.SectionTitle {
      text: "Disk device"
      foreground: page.fg
      fontFamily: page.fontFamily
    }

    Text {
      width: parent.width
      wrapMode: Text.Wrap
      textFormat: Text.PlainText
      text: "Auto follows / and sums all disks"
      color: page.muted
      font.family: page.fontFamily
      font.pixelSize: Style.font.caption
      renderType: Text.NativeRendering
    }

    Flow {
      width: parent.width
      spacing: Style.space(4)

      Repeater {
        model: page.diskOptions

        delegate: Components.PillButton {
          required property var modelData
          text: modelData && modelData.label ? String(modelData.label) : ""
          mono: true
          foreground: page.fg
          accent: page.accent
          monoFamily: page.monoFamily
          selected: page.diskDevice === (modelData ? modelData.value : "")
          onClicked: page.setSetting("selectedDiskDevice", modelData ? modelData.value : "")
        }
      }
    }
  }

  // -------------------------------------------------------------- about card
  Components.Card {
    foreground: page.fg

    Components.SectionTitle {
      text: "About"
      foreground: page.fg
      fontFamily: page.fontFamily
    }

    Components.KvRow {
      label: "Sampler"
      value: page.samplerStatus
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
    }

    Text {
      width: parent.width
      wrapMode: Text.Wrap
      textFormat: Text.PlainText
      text: "Cosmic Stats front-end for Omarchy. Telemetry, history and formatting come from the cosmic-stats-sampler helper binary."
      color: page.muted
      font.family: page.fontFamily
      font.pixelSize: Style.font.caption
      renderType: Text.NativeRendering
    }

    Text {
      textFormat: Text.PlainText
      text: "Build and install the sampler"
      color: page.fg
      font.family: page.fontFamily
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
      color: page.fg
      font.family: page.monoFamily
      font.pixelSize: Style.font.caption
      renderType: Text.NativeRendering
    }

    Text {
      width: parent.width
      wrapMode: Text.Wrap
      textFormat: Text.PlainText
      text: "Resolution order: omarchy/bin/ in the plugin folder, then ~/.local/bin/, then PATH."
      color: page.muted
      font.family: page.fontFamily
      font.pixelSize: Style.font.caption
      renderType: Text.NativeRendering
    }
  }
}
