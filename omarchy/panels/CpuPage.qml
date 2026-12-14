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
  property int topLimit: 8

  readonly property var cpu: snapshot && snapshot.cpu ? snapshot.cpu : ({})
  readonly property color fg: foreground
  readonly property color muted: Util.alpha(foreground, 0.62)
  readonly property color track: Util.alpha(foreground, 0.12)
  readonly property color cardBorder: Util.alpha(foreground, 0.09)
  readonly property color primary: Model.popupPrimaryColor("cpu", Model.num(cpu.usagePct), colorMode, foreground)
  readonly property color secondary: Model.popupSecondaryColor("cpu")
  readonly property var perCore: Model.list(cpu.perCorePct)
  readonly property var processes: Model.topProcesses(snapshot ? snapshot.processes : [], "cpuPct", topLimit)

  spacing: Style.space(8)

  // ---------------------------------------------------------- dashboard card
  Components.Card {
    foreground: page.fg

    Row {
      width: parent.width
      spacing: Style.space(12)

      Charts.Donut {
        width: Style.spaceReal(92)
        height: width
        pct: Model.num(page.cpu.usagePct)
        secondaryPct: Model.num(page.cpu.systemPct)
        color: page.primary
        secondaryColor: page.secondary
        trackColor: page.track
        strokeWidth: Style.space(8)
        centerValue: Model.textOf(page.cpu, "usage")
        centerLabel: "CPU"
        foreground: page.fg
        fontFamily: page.fontFamily
        monoFamily: page.monoFamily
      }

      Column {
        width: parent.width - Style.spaceReal(92) - Style.space(12)
        anchors.verticalCenter: parent.verticalCenter
        spacing: Style.space(4)

        Text {
          width: parent.width
          textFormat: Text.PlainText
          text: Model.textOf(page.cpu, "modelShort", "Processor")
          color: page.muted
          font.family: page.fontFamily
          font.pixelSize: Style.font.caption
          elide: Text.ElideRight
          renderType: Text.NativeRendering
        }

        Components.KvRow {
          label: "Temp"
          value: Model.textOf(page.cpu, "temp")
          foreground: page.fg
          fontFamily: page.fontFamily
          monoFamily: page.monoFamily
        }

        Components.KvRow {
          label: "Clock"
          value: Model.textOf(page.cpu, "freq")
          foreground: page.fg
          fontFamily: page.fontFamily
          monoFamily: page.monoFamily
        }

        Components.KvRow {
          label: "Uptime"
          value: Model.textOf(page.snapshot, "uptime")
          foreground: page.fg
          fontFamily: page.fontFamily
          monoFamily: page.monoFamily
        }
      }
    }
  }

  // ------------------------------------------------------ history + cores
  Components.Card {
    foreground: page.fg

    Item {
      width: parent.width
      height: Math.max(historyTitle.implicitHeight, historyLegend.implicitHeight)

      Components.SectionTitle {
        id: historyTitle
        anchors.left: parent.left
        anchors.verticalCenter: parent.verticalCenter
        text: "History"
        foreground: page.fg
        fontFamily: page.fontFamily
      }

      Row {
        id: historyLegend
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        spacing: Style.space(8)

        Components.LegendDot {
          label: "User"
          dotColor: page.primary
          foreground: page.fg
          fontFamily: page.fontFamily
        }

        Components.LegendDot {
          label: "Sys"
          dotColor: page.secondary
          foreground: page.fg
          fontFamily: page.fontFamily
        }
      }
    }

    Charts.LineChart {
      width: parent.width
      height: Style.spaceReal(68)
      series: Model.list(page.cpu.history)
      secondary: Model.list(page.cpu.systemHistory)
      color: page.primary
      secondaryColor: page.secondary
      maxValue: 100
      fill: true
      fillOpacity: 0.22
      borderColor: page.cardBorder
    }

    Text {
      visible: page.perCore.length > 0
      textFormat: Text.PlainText
      text: "Cores (" + page.perCore.length + ")"
      color: page.muted
      font.family: page.fontFamily
      font.pixelSize: Style.font.caption
      renderType: Text.NativeRendering
    }

    Charts.BarChart {
      visible: page.perCore.length > 0
      width: parent.width
      height: Style.spaceReal(46)
      bars: page.perCore
      fillColor: page.primary
      trackColor: page.track
      borderColor: page.cardBorder
    }
  }

  // -------------------------------------------------- breakdown + load avg
  Components.Card {
    foreground: page.fg

    Components.SectionTitle {
      text: "Breakdown"
      foreground: page.fg
      fontFamily: page.fontFamily
    }

    Components.KvRow {
      label: "User"
      value: Model.textOf(page.cpu, "user")
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
      showDot: true
      dotColor: page.primary
    }

    Components.KvRow {
      label: "System"
      value: Model.textOf(page.cpu, "system")
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
      showDot: true
      dotColor: page.secondary
    }

    Components.KvRow {
      label: "IO Wait"
      value: Model.textOf(page.cpu, "iowait")
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
      showDot: true
      dotColor: Model.WARN_COLOR
    }

    Components.KvRow {
      label: "Idle"
      value: Model.textOf(page.cpu, "idle")
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
      showDot: true
      dotColor: page.muted
    }

    Text {
      textFormat: Text.PlainText
      text: "Load Average"
      color: page.muted
      font.family: page.fontFamily
      font.pixelSize: Style.font.caption
      renderType: Text.NativeRendering
    }

    Row {
      width: parent.width
      spacing: Style.space(6)

      Components.LoadChip {
        width: (parent.width - Style.space(12)) / 3
        label: "1m"
        value: Model.textOf(page.cpu, "load1")
        foreground: page.fg
        fontFamily: page.fontFamily
        monoFamily: page.monoFamily
      }

      Components.LoadChip {
        width: (parent.width - Style.space(12)) / 3
        label: "5m"
        value: Model.textOf(page.cpu, "load5")
        foreground: page.fg
        fontFamily: page.fontFamily
        monoFamily: page.monoFamily
      }

      Components.LoadChip {
        width: (parent.width - Style.space(12)) / 3
        label: "15m"
        value: Model.textOf(page.cpu, "load15")
        foreground: page.fg
        fontFamily: page.fontFamily
        monoFamily: page.monoFamily
      }
    }
  }

  // --------------------------------------------------------- top processes
  Components.Card {
    foreground: page.fg

    Components.SectionTitle {
      text: "Top Processes"
      foreground: page.fg
      fontFamily: page.fontFamily
    }

    Text {
      visible: page.processes.length === 0
      textFormat: Text.PlainText
      text: "No process samples yet"
      color: page.muted
      font.family: page.fontFamily
      font.pixelSize: Style.font.bodySmall
      renderType: Text.NativeRendering
    }

    Repeater {
      model: page.processes

      delegate: Components.KvRow {
        required property var modelData
        label: Model.textOf(modelData, "name", modelData && modelData.name ? modelData.name : "--")
        value: Model.textOf(modelData, "cpu")
        foreground: page.fg
        fontFamily: page.fontFamily
        monoFamily: page.monoFamily
        labelMuted: false
        valueMuted: true
      }
    }
  }
}
