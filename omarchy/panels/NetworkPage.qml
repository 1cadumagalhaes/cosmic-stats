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

  readonly property var net: snapshot && snapshot.network ? snapshot.network : ({})
  readonly property var interfaces: Model.list(net.interfaces)
  readonly property color fg: foreground
  readonly property color muted: Util.alpha(foreground, 0.62)
  readonly property color cardBorder: Util.alpha(foreground, 0.09)
  readonly property color downColor: Model.popupPrimaryColor("network", 40, colorMode, foreground)
  readonly property color upColor: Model.popupSecondaryColor("network")
  readonly property string selectedSetting: String(Model.setting(settings, "selectedNetworkIface") || "")
  readonly property var activeIface: {
    var list = page.interfaces
    if (list.length === 0) return null
    var selected = page.net.selected ? String(page.net.selected) : ""
    for (var i = 0; i < list.length; i++) {
      if (list[i] && String(list[i].name || "") === selected) return list[i]
    }
    return list[0]
  }
  readonly property string statusLabel: {
    if (!page.activeIface) return "No interface"
    var name = String(page.activeIface.name || "--")
    return name + " · " + (page.activeIface.isUp ? "UP" : "DOWN")
  }
  readonly property color statusColor: page.activeIface && page.activeIface.isUp
    ? Model.OK_COLOR : page.muted
  readonly property int bigSize: Math.round(Style.font.title * 16 / 14)

  spacing: Style.space(8)

  function selectInterface(name) {
    if (!page.hostWidget) return
    page.hostWidget.setSetting("selectedNetworkIface", name || "")
  }

  // ---------------------------------------------------------- dashboard card
  Components.Card {
    foreground: page.fg

    Item {
      width: parent.width
      height: Math.max(throughputTitle.implicitHeight, statusBadge.implicitHeight)

      Components.SectionTitle {
        id: throughputTitle
        anchors.left: parent.left
        anchors.verticalCenter: parent.verticalCenter
        text: "Throughput"
        foreground: page.fg
        fontFamily: page.fontFamily
      }

      Components.Badge {
        id: statusBadge
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        text: page.statusLabel
        color: page.statusColor
        monoFamily: page.monoFamily
      }
    }

    Row {
      width: parent.width
      spacing: Style.space(10)

      Column {
        width: (parent.width - Style.space(10)) / 2
        spacing: Style.space(2)

        Row {
          spacing: Style.space(4)
          Text {
            anchors.verticalCenter: parent.verticalCenter
            textFormat: Text.PlainText
            text: "↓"
            color: page.downColor
            font.family: page.monoFamily
            font.pixelSize: Style.font.bodySmall
            renderType: Text.NativeRendering
          }
          Text {
            anchors.verticalCenter: parent.verticalCenter
            textFormat: Text.PlainText
            text: "Download"
            color: page.muted
            font.family: page.fontFamily
            font.pixelSize: Style.font.caption
            renderType: Text.NativeRendering
          }
        }

        Text {
          textFormat: Text.PlainText
          text: Model.textOf(page.net, "rx")
          color: page.downColor
          font.family: page.monoFamily
          font.pixelSize: page.bigSize
          renderType: Text.NativeRendering
        }

        Text {
          textFormat: Text.PlainText
          text: Model.textOf(page.net, "peakRx")
          color: page.muted
          font.family: page.monoFamily
          font.pixelSize: Style.font.caption
          elide: Text.ElideRight
          width: parent.width
          renderType: Text.NativeRendering
        }
      }

      Column {
        width: (parent.width - Style.space(10)) / 2
        spacing: Style.space(2)

        Row {
          spacing: Style.space(4)
          Text {
            anchors.verticalCenter: parent.verticalCenter
            textFormat: Text.PlainText
            text: "↑"
            color: page.upColor
            font.family: page.monoFamily
            font.pixelSize: Style.font.bodySmall
            renderType: Text.NativeRendering
          }
          Text {
            anchors.verticalCenter: parent.verticalCenter
            textFormat: Text.PlainText
            text: "Upload"
            color: page.muted
            font.family: page.fontFamily
            font.pixelSize: Style.font.caption
            renderType: Text.NativeRendering
          }
        }

        Text {
          textFormat: Text.PlainText
          text: Model.textOf(page.net, "tx")
          color: page.upColor
          font.family: page.monoFamily
          font.pixelSize: page.bigSize
          renderType: Text.NativeRendering
        }

        Text {
          textFormat: Text.PlainText
          text: Model.textOf(page.net, "peakTx")
          color: page.muted
          font.family: page.monoFamily
          font.pixelSize: Style.font.caption
          elide: Text.ElideRight
          width: parent.width
          renderType: Text.NativeRendering
        }
      }
    }
  }

  // ----------------------------------------------------------- history card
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
          label: "Up"
          dotColor: page.upColor
          foreground: page.fg
          fontFamily: page.fontFamily
        }

        Components.LegendDot {
          label: "Down"
          dotColor: page.downColor
          foreground: page.fg
          fontFamily: page.fontFamily
        }
      }
    }

    Charts.DualRateChart {
      width: parent.width
      height: Style.spaceReal(72)
      topValues: Model.list(page.net.txHistory)
      bottomValues: Model.list(page.net.rxHistory)
      topColor: page.upColor
      bottomColor: page.downColor
      borderColor: page.cardBorder
    }
  }

  // ------------------------------------- session, details and interface list
  Components.Card {
    foreground: page.fg

    Item {
      width: parent.width
      height: Math.max(sessionTitle.implicitHeight, resetButton.implicitHeight)

      Components.SectionTitle {
        id: sessionTitle
        anchors.left: parent.left
        anchors.verticalCenter: parent.verticalCenter
        text: "Session"
        foreground: page.fg
        fontFamily: page.fontFamily
      }

      Components.PillButton {
        id: resetButton
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        text: "Reset"
        foreground: page.fg
        accent: page.downColor
        fontFamily: page.fontFamily
        onClicked: if (page.hostWidget) page.hostWidget.resetNetwork()
      }
    }

    Components.KvRow {
      label: "Session Down"
      value: Model.textOf(page.net, "sessionRx")
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
      showDot: true
      dotColor: page.downColor
    }

    Components.KvRow {
      label: "Session Up"
      value: Model.textOf(page.net, "sessionTx")
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
      showDot: true
      dotColor: page.upColor
    }

    Components.SectionTitle {
      visible: page.activeIface !== null
      text: "Interface Details"
      foreground: page.fg
      fontFamily: page.fontFamily
    }

    Components.KvRow {
      visible: page.activeIface !== null
      label: "MAC"
      value: page.activeIface && page.activeIface.mac ? String(page.activeIface.mac) : "--"
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
    }

    Components.KvRow {
      visible: page.activeIface !== null
      label: "Link Speed"
      value: Model.textOf(page.activeIface, "speed")
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
    }

    Components.KvRow {
      visible: page.activeIface !== null
      label: "IPv4"
      value: page.activeIface && page.activeIface.ipv4 ? String(page.activeIface.ipv4) : "--"
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
    }

    Components.KvRow {
      visible: page.activeIface !== null
      label: "IPv6"
      value: page.activeIface && page.activeIface.ipv6 ? String(page.activeIface.ipv6) : "--"
      foreground: page.fg
      fontFamily: page.fontFamily
      monoFamily: page.monoFamily
    }

    Components.SectionTitle {
      visible: page.interfaces.length > 0
      text: "Interface"
      foreground: page.fg
      fontFamily: page.fontFamily
    }

    Flow {
      visible: page.interfaces.length > 0
      width: parent.width
      spacing: Style.space(4)

      Components.PillButton {
        text: "Auto"
        selected: page.selectedSetting === ""
        foreground: page.fg
        accent: page.downColor
        fontFamily: page.fontFamily
        mono: true
        onClicked: page.selectInterface("")
      }

      Repeater {
        model: page.interfaces

        delegate: Components.PillButton {
          required property var modelData
          readonly property string ifaceName: modelData && modelData.name ? String(modelData.name) : ""
          text: ifaceName
          selected: page.selectedSetting === ifaceName
          foreground: page.fg
          accent: page.downColor
          fontFamily: page.fontFamily
          mono: true
          onClicked: page.selectInterface(ifaceName)
        }
      }
    }

    Repeater {
      model: page.interfaces

      delegate: Rectangle {
        id: ifaceRow
        required property var modelData
        readonly property string ifaceName: modelData && modelData.name ? String(modelData.name) : "--"
        readonly property bool selected: page.selectedSetting === ifaceName
        readonly property bool up: modelData && modelData.isUp === true
        readonly property bool physical: modelData && modelData.isPhysical === true

        width: parent.width
        implicitHeight: ifaceCol.implicitHeight + Style.space(12)
        height: implicitHeight
        radius: 6
        color: selected ? Util.alpha(page.downColor, 0.10)
          : (mouse.containsMouse ? Util.alpha(page.fg, 0.05) : "transparent")
        border.width: selected ? 1 : 0
        border.color: Util.alpha(page.downColor, 0.35)

        Column {
          id: ifaceCol
          anchors.left: parent.left
          anchors.right: parent.right
          anchors.verticalCenter: parent.verticalCenter
          anchors.leftMargin: Style.space(6)
          anchors.rightMargin: Style.space(6)
          spacing: Style.space(2)

          Item {
            width: parent.width
            height: Math.max(ifaceNameText.implicitHeight, ifaceBadges.implicitHeight)

            Text {
              id: ifaceNameText
              anchors.left: parent.left
              anchors.right: ifaceBadges.left
              anchors.rightMargin: Style.space(6)
              anchors.verticalCenter: parent.verticalCenter
              textFormat: Text.PlainText
              text: ifaceRow.ifaceName
              color: page.fg
              font.family: page.monoFamily
              font.pixelSize: Style.font.bodySmall
              elide: Text.ElideRight
              renderType: Text.NativeRendering
            }

            Row {
              id: ifaceBadges
              anchors.right: parent.right
              anchors.verticalCenter: parent.verticalCenter
              spacing: Style.space(4)

              Components.Badge {
                text: ifaceRow.up ? "UP" : "DOWN"
                color: ifaceRow.up ? Model.OK_COLOR : page.muted
                monoFamily: page.monoFamily
              }

              Components.Badge {
                text: ifaceRow.physical ? "Physical" : "Virtual"
                color: page.muted
                monoFamily: page.monoFamily
              }
            }
          }

          Text {
            width: parent.width
            textFormat: Text.PlainText
            text: Model.textOf(ifaceRow.modelData, "rx") + " ↓ · "
              + Model.textOf(ifaceRow.modelData, "tx") + " ↑"
            color: page.fg
            font.family: page.monoFamily
            font.pixelSize: Style.font.caption
            elide: Text.ElideRight
            renderType: Text.NativeRendering
          }

          Text {
            width: parent.width
            textFormat: Text.PlainText
            text: (ifaceRow.modelData && ifaceRow.modelData.ipv4 ? String(ifaceRow.modelData.ipv4) : "--")
              + " · " + (ifaceRow.modelData && ifaceRow.modelData.ipv6 ? String(ifaceRow.modelData.ipv6) : "--")
            color: page.muted
            font.family: page.monoFamily
            font.pixelSize: Style.font.caption
            elide: Text.ElideRight
            renderType: Text.NativeRendering
          }

          Text {
            width: parent.width
            textFormat: Text.PlainText
            text: (ifaceRow.modelData && ifaceRow.modelData.mac ? String(ifaceRow.modelData.mac) : "--")
              + " · " + Model.textOf(ifaceRow.modelData, "speed")
            color: page.muted
            font.family: page.monoFamily
            font.pixelSize: Style.font.caption
            elide: Text.ElideRight
            renderType: Text.NativeRendering
          }
        }

        MouseArea {
          id: mouse
          anchors.fill: parent
          hoverEnabled: true
          cursorShape: Qt.PointingHandCursor
          onClicked: page.selectInterface(ifaceRow.ifaceName)
        }
      }
    }
  }
}
