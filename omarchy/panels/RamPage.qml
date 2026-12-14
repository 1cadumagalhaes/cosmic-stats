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

  readonly property var mem: snapshot && snapshot.memory ? snapshot.memory : ({})
  readonly property color fg: foreground
  readonly property color muted: Util.alpha(foreground, 0.62)
  readonly property color track: Util.alpha(foreground, 0.12)
  readonly property color cardBorder: Util.alpha(foreground, 0.09)
  readonly property color primary: Model.popupPrimaryColor("ram", Model.num(mem.usagePct), colorMode, foreground)
  readonly property color cacheColor: Model.WARN_COLOR
  readonly property color swapColor: Model.popupSecondaryColor("ram")
  readonly property real appPct: Model.pctOf(mem.appBytes, mem.totalBytes)
  readonly property real cachedPct: Model.pctOf(mem.cachedBytes, mem.totalBytes)
  readonly property real donutSecondary: Math.min(cachedPct, Model.num(mem.usagePct))
  readonly property var processes: Model.topProcesses(snapshot ? snapshot.processes : [], "memBytes", topLimit)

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
        pct: Model.num(page.mem.usagePct)
        secondaryPct: page.donutSecondary
        color: page.primary
        secondaryColor: page.cacheColor
        trackColor: page.track
        strokeWidth: Style.space(8)
        centerValue: Model.textOf(page.mem, "usage")
        centerLabel: "RAM"
        foreground: page.fg
        fontFamily: page.fontFamily
        monoFamily: page.monoFamily
      }

      Column {
        width: parent.width - Style.spaceReal(92) - Style.space(12)
        anchors.verticalCenter: parent.verticalCenter
        spacing: Style.space(4)

        Components.KvRow {
          label: "Used"
          value: Model.textOf(page.mem, "usedOfTotal")
          foreground: page.fg
          fontFamily: page.fontFamily
          monoFamily: page.monoFamily
        }

        Components.KvRow {
          label: "Swap"
          value: Model.num(page.mem.swapTotalBytes) > 0
            ? Model.textOf(page.mem, "swapUsedOfTotal") : "Disabled"
          foreground: page.fg
          fontFamily: page.fontFamily
          monoFamily: page.monoFamily
        }

        Components.KvRow {
          label: "Pressure"
          value: Model.textOf(page.mem, "pressure")
          foreground: page.fg
          fontFamily: page.fontFamily
          monoFamily: page.monoFamily
        }
      }
    }
  }

  // ------------------------------------------------------------ history card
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
          label: "RAM"
          dotColor: page.primary
          foreground: page.fg
          fontFamily: page.fontFamily
        }

        Components.LegendDot {
          label: "Swap"
          dotColor: page.swapColor
          foreground: page.fg
          fontFamily: page.fontFamily
        }
      }
    }

    Charts.LineChart {
      width: parent.width
      height: Style.spaceReal(68)
      series: Model.list(page.mem.history)
      secondary: Model.list(page.mem.swapHistory)
      color: page.primary
      secondaryColor: page.swapColor
      maxValue: 100
      fill: true
      fillOpacity: 0.22
      borderColor: page.cardBorder
    }
  }

  // ------------------------------------------------------ memory breakdown
  Components.Card {
    foreground: page.fg

    Components.SectionTitle {
      text: "Memory Breakdown"
      foreground: page.fg
      fontFamily: page.fontFamily
    }

    Charts.SegmentedBar {
      width: parent.width
      height: Style.spaceReal(10)
      trackColor: page.track
      segments: [
        { value: page.appPct, color: page.primary },
        { value: page.cachedPct, color: page.cacheColor }
      ]
    }

    Components.KvRow {
      label: "Used"
      value: Model.textOf(page.mem, "used")
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
    }

    Components.KvRow {
      label: "App"
      value: Model.textOf(page.mem, "app")
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
      showDot: true
      dotColor: page.primary
    }

    Components.KvRow {
      label: "Cache"
      value: Model.textOf(page.mem, "cached")
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
      showDot: true
      dotColor: page.cacheColor
    }

    Components.KvRow {
      label: "Available"
      value: Model.textOf(page.mem, "available")
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
    }

    Components.KvRow {
      label: "Swap"
      value: Model.num(page.mem.swapTotalBytes) > 0
        ? Model.textOf(page.mem, "swapUsedOfTotal") : "Disabled"
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
      showDot: true
      dotColor: page.swapColor
    }

    Components.KvRow {
      label: "zram"
      value: Model.textOf(page.mem, "zram")
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
    }

    Components.KvRow {
      label: "Pressure"
      value: Model.textOf(page.mem, "pressure")
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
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
        value: Model.textOf(modelData, "mem")
        foreground: page.fg
        fontFamily: page.fontFamily
        monoFamily: page.monoFamily
        labelMuted: false
        valueMuted: true
      }
    }
  }
}
