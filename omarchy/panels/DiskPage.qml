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

  readonly property var disk: snapshot && snapshot.disk ? snapshot.disk : ({})
  readonly property var mounts: Model.list(disk.mounts)
  readonly property var devices: Model.list(disk.devices)
  readonly property color fg: foreground
  readonly property color muted: Util.alpha(foreground, 0.62)
  readonly property color track: Util.alpha(foreground, 0.12)
  readonly property color cardBorder: Util.alpha(foreground, 0.09)
  readonly property color primary: Model.popupPrimaryColor("disk", Model.num(disk.usagePct), colorMode, foreground)
  readonly property color readColor: Model.popupPrimaryColor("cpu", 30, colorMode, foreground)
  readonly property color writeColor: Model.popupSecondaryColor("disk")
  readonly property var ioProcesses: Model.topIoProcesses(disk.ioProcesses || [], topLimit)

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
        pct: Model.num(page.disk.usagePct)
        color: page.primary
        trackColor: page.track
        strokeWidth: Style.space(8)
        centerValue: Model.textOf(page.disk, "usage")
        centerLabel: "DISK"
        foreground: page.fg
        fontFamily: page.fontFamily
        monoFamily: page.monoFamily
      }

      Column {
        width: parent.width - Style.spaceReal(92) - Style.space(12)
        anchors.verticalCenter: parent.verticalCenter
        spacing: Style.space(4)

        Components.KvRow {
          label: "Read/s"
          value: Model.textOf(page.disk, "read")
          foreground: page.fg
          fontFamily: page.fontFamily
          monoFamily: page.monoFamily
          showDot: true
          dotColor: page.readColor
        }

        Components.KvRow {
          label: "Write/s"
          value: Model.textOf(page.disk, "write")
          foreground: page.fg
          fontFamily: page.fontFamily
          monoFamily: page.monoFamily
          showDot: true
          dotColor: page.writeColor
        }

        Components.KvRow {
          label: "Total Read"
          value: Model.textOf(page.disk, "totalRead")
          foreground: page.fg
          fontFamily: page.fontFamily
          monoFamily: page.monoFamily
        }

        Components.KvRow {
          label: "Total Written"
          value: Model.textOf(page.disk, "totalWrite")
          foreground: page.fg
          fontFamily: page.fontFamily
          monoFamily: page.monoFamily
        }
      }
    }
  }

  // --------------------------------------------------------- throughput card
  Components.Card {
    foreground: page.fg

    Item {
      width: parent.width
      height: Math.max(throughputTitle.implicitHeight, throughputLegend.implicitHeight)

      Components.SectionTitle {
        id: throughputTitle
        anchors.left: parent.left
        anchors.verticalCenter: parent.verticalCenter
        text: "Throughput"
        foreground: page.fg
        fontFamily: page.fontFamily
      }

      Row {
        id: throughputLegend
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        spacing: Style.space(8)

        Components.LegendDot {
          label: "Read"
          dotColor: page.readColor
          foreground: page.fg
          fontFamily: page.fontFamily
        }

        Components.LegendDot {
          label: "Write"
          dotColor: page.writeColor
          foreground: page.fg
          fontFamily: page.fontFamily
        }
      }
    }

    Charts.DualRateChart {
      width: parent.width
      height: Style.spaceReal(68)
      topValues: Model.list(page.disk.readHistory)
      bottomValues: Model.list(page.disk.writeHistory)
      topColor: page.readColor
      bottomColor: page.writeColor
      borderColor: page.cardBorder
    }
  }

  // ------------------------------------------------------- storage card
  Components.Card {
    foreground: page.fg

    Components.SectionTitle {
      text: "Filesystems"
      foreground: page.fg
      fontFamily: page.fontFamily
    }

    Text {
      visible: page.mounts.length === 0
      textFormat: Text.PlainText
      text: "No mounted filesystems detected"
      color: page.muted
      font.family: page.fontFamily
      font.pixelSize: Style.font.bodySmall
      renderType: Text.NativeRendering
    }

    Repeater {
      model: page.mounts

      delegate: Column {
        id: mountRow
        required property var modelData
        readonly property string mountPoint: modelData && modelData.mountPoint ? String(modelData.mountPoint) : "/"
        readonly property string fsType: modelData && modelData.fsType ? String(modelData.fsType) : ""
        readonly property string device: modelData && modelData.device ? String(modelData.device) : "--"

        width: parent.width
        spacing: Style.space(4)

        Item {
          width: parent.width
          height: Math.max(mountLabel.implicitHeight, mountBadge.implicitHeight)

          Text {
            id: mountLabel
            anchors.left: parent.left
            anchors.right: mountBadge.left
            anchors.rightMargin: Style.space(6)
            anchors.verticalCenter: parent.verticalCenter
            textFormat: Text.PlainText
            text: mountRow.mountPoint
            color: page.fg
            font.family: page.monoFamily
            font.pixelSize: Style.font.bodySmall
            elide: Text.ElideRight
            renderType: Text.NativeRendering
          }

          Components.Badge {
            id: mountBadge
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            text: mountRow.fsType
            color: page.muted
            monoFamily: page.monoFamily
          }
        }

        Text {
          width: parent.width
          textFormat: Text.PlainText
          text: mountRow.device
          color: page.muted
          font.family: page.monoFamily
          font.pixelSize: Style.font.caption
          elide: Text.ElideRight
          renderType: Text.NativeRendering
        }

        Charts.SegmentedBar {
          width: parent.width
          height: Style.spaceReal(8)
          trackColor: page.track
          segments: [
            { value: Model.num(mountRow.modelData ? mountRow.modelData.usagePct : 0), color: page.primary }
          ]
        }

        Item {
          width: parent.width
          height: Math.max(mountUsage.implicitHeight, mountPct.implicitHeight)

          Text {
            id: mountUsage
            anchors.left: parent.left
            anchors.right: mountPct.left
            anchors.rightMargin: Style.space(8)
            anchors.verticalCenter: parent.verticalCenter
            textFormat: Text.PlainText
            text: Model.textOf(mountRow.modelData, "used") + " / "
              + Model.textOf(mountRow.modelData, "total") + " ("
              + Model.textOf(mountRow.modelData, "available") + " free)"
            color: page.muted
            font.family: page.monoFamily
            font.pixelSize: Style.font.caption
            elide: Text.ElideRight
            renderType: Text.NativeRendering
          }

          Text {
            id: mountPct
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            textFormat: Text.PlainText
            text: Model.textOf(mountRow.modelData, "usage")
            color: page.fg
            font.family: page.monoFamily
            font.pixelSize: Style.font.caption
            renderType: Text.NativeRendering
          }
        }
      }
    }

    Rectangle {
      visible: page.devices.length > 0
      width: parent.width
      height: 1
      color: page.cardBorder
    }

    Components.SectionTitle {
      visible: page.devices.length > 0
      text: "Physical Disks"
      foreground: page.fg
      fontFamily: page.fontFamily
    }

    Repeater {
      model: page.devices

      delegate: Column {
        id: deviceRow
        required property var modelData
        readonly property string deviceTitle: {
          if (!modelData) return "--"
          var model = modelData.model ? String(modelData.model) : ""
          var name = modelData.name ? String(modelData.name) : ""
          return model !== "" ? model + " (" + name + ")" : name
        }

        width: parent.width
        spacing: Style.space(3)

        Item {
          width: parent.width
          height: Math.max(deviceName.implicitHeight, deviceTemp.implicitHeight)

          Text {
            id: deviceName
            anchors.left: parent.left
            anchors.right: deviceTemp.left
            anchors.rightMargin: Style.space(6)
            anchors.verticalCenter: parent.verticalCenter
            textFormat: Text.PlainText
            text: deviceRow.deviceTitle
            color: page.fg
            font.family: page.fontFamily
            font.pixelSize: Style.font.bodySmall
            elide: Text.ElideRight
            renderType: Text.NativeRendering
          }

          Components.Badge {
            id: deviceTemp
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            text: Model.textOf(deviceRow.modelData, "temp")
            color: page.muted
            monoFamily: page.monoFamily
          }
        }

        Text {
          width: parent.width
          textFormat: Text.PlainText
          text: Model.textOf(deviceRow.modelData, "total") + "  ·  R "
            + Model.textOf(deviceRow.modelData, "read") + "  ·  W "
            + Model.textOf(deviceRow.modelData, "write")
          color: page.muted
          font.family: page.monoFamily
          font.pixelSize: Style.font.caption
          elide: Text.ElideRight
          renderType: Text.NativeRendering
        }

        Charts.DualRateChart {
          width: parent.width
          height: Style.spaceReal(26)
          topValues: Model.list(deviceRow.modelData ? deviceRow.modelData.readHistory : [])
          bottomValues: Model.list(deviceRow.modelData ? deviceRow.modelData.writeHistory : [])
          topColor: page.readColor
          bottomColor: page.writeColor
          borderColor: page.cardBorder
        }
      }
    }
  }

  // ---------------------------------------------------- disk I/O processes
  Components.Card {
    foreground: page.fg

    Components.SectionTitle {
      text: "Disk I/O Processes"
      foreground: page.fg
      fontFamily: page.fontFamily
    }

    Text {
      visible: page.ioProcesses.length === 0
      textFormat: Text.PlainText
      text: "No active disk I/O processes"
      color: page.muted
      font.family: page.fontFamily
      font.pixelSize: Style.font.bodySmall
      renderType: Text.NativeRendering
    }

    Repeater {
      model: page.ioProcesses

      delegate: Components.KvRow {
        required property var modelData
        label: Model.textOf(modelData, "name", modelData && modelData.name ? modelData.name : "--")
        value: "R " + Model.textOf(modelData, "read") + " · W " + Model.textOf(modelData, "write")
        foreground: page.fg
        fontFamily: page.fontFamily
        monoFamily: page.monoFamily
        labelMuted: false
        valueMuted: true
      }
    }

    Text {
      visible: page.disk.ioProcessesRestricted === true
      width: parent.width
      wrapMode: Text.Wrap
      textFormat: Text.PlainText
      text: "Note: per-process I/O counters are restricted for other users' processes."
      color: page.muted
      font.family: page.fontFamily
      font.pixelSize: Style.font.caption
      renderType: Text.NativeRendering
    }
  }
}
