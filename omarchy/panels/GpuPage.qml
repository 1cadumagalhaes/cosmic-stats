import QtQuick
import qs.Commons
import qs.Commons as Commons
import "../Model.js" as Model
import "../components" as Components
import "../charts" as Charts

Column {
  id: page

  property var snapshot: ({})
  property var settings: ({})
  property var hostWidget: null
  property string colorMode: "Monochrome"
  property color foreground: Commons.Color.popups.text
  property string fontFamily: Style.font.family
  property string monoFamily: "monospace"

  readonly property var gpu: snapshot && snapshot.gpu ? snapshot.gpu : ({})
  readonly property bool available: page.gpu.available === true
  readonly property color fg: foreground
  readonly property color muted: Util.alpha(foreground, 0.62)
  readonly property color track: Util.alpha(foreground, 0.12)
  readonly property color cardBorder: Util.alpha(foreground, 0.09)
  readonly property color primary: Model.popupPrimaryColor("gpu", Model.num(page.gpu.usagePct), colorMode, foreground)
  readonly property color vramColor: Model.popupSecondaryColor("gpu")
  readonly property string backend: page.gpu.backend ? String(page.gpu.backend) : "GPU"
  readonly property string gpuTitle: Model.textOf(page.gpu, "nameShort",
    page.gpu.name ? String(page.gpu.name) : "GPU")
  readonly property var gpuProcesses: Model.topProcesses(page.gpu.processes || [], "vramBytes", 8)

  spacing: Style.space(8)

  Components.Card {
    visible: !page.available
    foreground: page.fg

    Components.SectionTitle {
      text: "No Supported GPU Detected"
      foreground: page.fg
      fontFamily: page.fontFamily
    }

    Text {
      width: parent.width
      wrapMode: Text.Wrap
      textFormat: Text.PlainText
      text: "No NVIDIA (NVML) or AMD DRM GPU telemetry device was found on this system."
      color: page.muted
      font.family: page.fontFamily
      font.pixelSize: Style.font.bodySmall
      renderType: Text.NativeRendering
    }
  }

  // ---------------------------------------------------------- dashboard card
  Components.Card {
    visible: page.available
    foreground: page.fg

    Row {
      width: parent.width
      spacing: Style.space(12)

      Charts.Donut {
        width: Style.spaceReal(92)
        height: width
        pct: Model.num(page.gpu.usagePct)
        color: page.primary
        trackColor: page.track
        strokeWidth: Style.space(8)
        centerValue: Model.textOf(page.gpu, "usage")
        centerLabel: "GPU"
        foreground: page.fg
        fontFamily: page.fontFamily
        monoFamily: page.monoFamily
      }

      Column {
        width: parent.width - Style.spaceReal(92) - Style.space(12)
        anchors.verticalCenter: parent.verticalCenter
        spacing: Style.space(4)

        Item {
          width: parent.width
          height: Math.max(title.implicitHeight, badge.implicitHeight)

          Text {
            id: title
            anchors.left: parent.left
            anchors.right: badge.left
            anchors.rightMargin: Style.space(6)
            anchors.verticalCenter: parent.verticalCenter
            textFormat: Text.PlainText
            text: page.gpuTitle
            color: page.fg
            font.family: page.fontFamily
            font.pixelSize: Style.font.bodySmall
            elide: Text.ElideRight
            renderType: Text.NativeRendering
          }

          Components.Badge {
            id: badge
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            text: page.backend
            color: page.primary
            monoFamily: page.monoFamily
          }
        }

        Components.KvRow {
          label: "VRAM"
          value: Model.textOf(page.gpu, "memUsedOfTotal")
          foreground: page.fg
          fontFamily: page.fontFamily
          monoFamily: page.monoFamily
        }

        Components.KvRow {
          label: "Temp"
          value: Model.textOf(page.gpu, "temp")
          foreground: page.fg
          fontFamily: page.fontFamily
          monoFamily: page.monoFamily
        }

        Components.KvRow {
          label: "Power"
          value: Model.textOf(page.gpu, "power")
          foreground: page.fg
          fontFamily: page.fontFamily
          monoFamily: page.monoFamily
        }
      }
    }
  }

  // ----------------------------------------------------------- history card
  Components.Card {
    visible: page.available
    foreground: page.fg

    Components.SectionTitle {
      text: "GPU Utilization"
      foreground: page.fg
      fontFamily: page.fontFamily
    }

    Charts.LineChart {
      width: parent.width
      height: Style.spaceReal(64)
      series: Model.list(page.gpu.history)
      color: page.primary
      maxValue: 100
      fill: true
      fillOpacity: 0.22
      borderColor: page.cardBorder
    }

    Text {
      textFormat: Text.PlainText
      text: "VRAM Utilization"
      color: page.muted
      font.family: page.fontFamily
      font.pixelSize: Style.font.caption
      renderType: Text.NativeRendering
    }

    Charts.LineChart {
      width: parent.width
      height: Style.spaceReal(44)
      series: Model.list(page.gpu.memHistory)
      color: page.vramColor
      maxValue: 100
      fill: true
      fillOpacity: 0.20
      borderColor: page.cardBorder
    }
  }

  // ----------------------------------------------------------- details card
  Components.Card {
    visible: page.available
    foreground: page.fg

    Components.SectionTitle {
      text: "Details"
      foreground: page.fg
      fontFamily: page.fontFamily
    }

    Charts.SegmentedBar {
      width: parent.width
      height: Style.spaceReal(10)
      trackColor: page.track
      segments: [
        { value: Model.num(page.gpu.memUsagePct), color: page.vramColor }
      ]
    }

    Components.KvRow {
      label: "Utilization"
      value: Model.textOf(page.gpu, "usage1dp")
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
    }

    Components.KvRow {
      label: "VRAM"
      value: Model.textOf(page.gpu, "memUsageParen")
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
    }

    Components.KvRow {
      label: "Temperature"
      value: Model.textOf(page.gpu, "temp")
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
    }

    Components.KvRow {
      label: "Power"
      value: Model.textOf(page.gpu, "powerOfLimit")
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
    }

    Components.KvRow {
      label: "Fan"
      value: Model.textOf(page.gpu, "fan")
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
    }

    Components.KvRow {
      label: "Core Clock"
      value: Model.textOf(page.gpu, "freq")
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
    }

    Components.KvRow {
      visible: Model.textOf(page.gpu, "memFreq", "") !== ""
      label: "Mem Clock"
      value: Model.textOf(page.gpu, "memFreq")
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
    }
  }

  // -------------------------------------------------- top GPU processes card
  Components.Card {
    visible: page.available
    foreground: page.fg

    Components.SectionTitle {
      text: "Top GPU Processes"
      foreground: page.fg
      fontFamily: page.fontFamily
    }

    Text {
      visible: page.gpuProcesses.length === 0
      textFormat: Text.PlainText
      text: "No active GPU processes"
      color: page.muted
      font.family: page.fontFamily
      font.pixelSize: Style.font.bodySmall
      renderType: Text.NativeRendering
    }

    Repeater {
      model: page.gpuProcesses

      delegate: Components.KvRow {
        required property var modelData
        label: Model.textOf(modelData, "name", modelData && modelData.name ? modelData.name : "--")
        value: Model.textOf(modelData, "vram")
        foreground: page.fg
        fontFamily: page.fontFamily
        monoFamily: page.monoFamily
        labelMuted: false
        valueMuted: true
      }
    }
  }
}
