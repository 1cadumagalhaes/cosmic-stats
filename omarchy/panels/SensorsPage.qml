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

  readonly property var sensors: snapshot && snapshot.sensors ? snapshot.sensors : ({})
  readonly property var readings: Model.list(sensors.readings)
  readonly property var expandedIds: hostWidget && hostWidget.expandedSensors
    ? hostWidget.expandedSensors : ({})
  readonly property color fg: foreground
  readonly property color muted: Util.alpha(foreground, 0.62)
  readonly property color cardBorder: Util.alpha(foreground, 0.09)
  readonly property var groups: {
    var grouped = Model.sensorGroups(page.readings)
    var out = []
    if (grouped.temps.length > 0) {
      out.push({
        title: "Temperatures",
        readings: grouped.temps,
        accent: Model.popupPrimaryColor("sensors", 60, page.colorMode, page.foreground),
        defaultMax: 100
      })
    }
    if (grouped.fans.length > 0) {
      out.push({
        title: "Fans",
        readings: grouped.fans,
        accent: Model.popupPrimaryColor("gpu", 50, page.colorMode, page.foreground),
        defaultMax: 4000
      })
    }
    if (grouped.power.length > 0) {
      out.push({
        title: "Power",
        readings: grouped.power,
        accent: Model.popupPrimaryColor("disk", 50, page.colorMode, page.foreground),
        defaultMax: 250
      })
    }
    if (grouped.voltage.length > 0) {
      out.push({
        title: "Voltage",
        readings: grouped.voltage,
        accent: Model.popupPrimaryColor("ram", 50, page.colorMode, page.foreground),
        defaultMax: 15
      })
    }
    if (grouped.other.length > 0) {
      out.push({
        title: "Other",
        readings: grouped.other,
        accent: page.foreground,
        defaultMax: 100
      })
    }
    return out
  }

  spacing: Style.space(8)

  Components.Card {
    visible: page.readings.length === 0
    foreground: page.fg

    Components.SectionTitle {
      text: "Sensors"
      foreground: page.fg
      fontFamily: page.fontFamily
    }

    Text {
      textFormat: Text.PlainText
      text: "No hardware sensors discovered"
      color: page.muted
      font.family: page.fontFamily
      font.pixelSize: Style.font.bodySmall
      renderType: Text.NativeRendering
    }
  }

  Repeater {
    model: page.groups

    delegate: Components.Card {
      id: groupCard
      required property var modelData
      readonly property string groupTitle: modelData && modelData.title ? String(modelData.title) : ""
      readonly property var groupReadings: modelData && modelData.readings ? modelData.readings : []
      readonly property color accent: modelData && modelData.accent ? modelData.accent : page.fg
      readonly property real defaultMax: modelData && modelData.defaultMax ? modelData.defaultMax : 100

      foreground: page.fg

      Components.SectionTitle {
        text: groupCard.groupTitle
        foreground: page.fg
        fontFamily: page.fontFamily
      }

      Repeater {
        model: groupCard.groupReadings

        delegate: Column {
          id: sensorDelegate
          required property var modelData
          readonly property string readingId: modelData && modelData.id ? String(modelData.id) : ""
          readonly property bool expanded: page.expandedIds[readingId] === true
          readonly property string readingTitle: Model.textOf(modelData, "title",
            modelData && modelData.label ? String(modelData.label) : "--")
          readonly property string readingValue: Model.textOf(modelData, "value")
          readonly property real chartFloor: Model.sensorIsPercentFan(modelData)
            ? 100 : groupCard.defaultMax
          readonly property real chartMax: {
            var top = chartFloor
            var hist = Model.list(modelData ? modelData.history : [])
            for (var i = 0; i < hist.length; i++) {
              var value = Model.num(hist[i], NaN)
              if (isFinite(value) && value > top) top = value
            }
            return Math.max(1, top)
          }

          width: parent.width
          spacing: Style.space(4)

          Rectangle {
            id: rowBg
            width: parent.width
            height: Math.max(titleText.implicitHeight, rightGroup.implicitHeight) + Style.space(8)
            radius: 6
            color: sensorDelegate.expanded
              ? Util.alpha(page.fg, 0.08)
              : (mouse.containsMouse ? Util.alpha(page.fg, 0.05) : "transparent")

            Text {
              id: titleText
              anchors.left: parent.left
              anchors.leftMargin: Style.space(6)
              anchors.right: rightGroup.left
              anchors.rightMargin: Style.space(6)
              anchors.verticalCenter: parent.verticalCenter
              textFormat: Text.PlainText
              text: sensorDelegate.readingTitle
              color: page.fg
              font.family: page.fontFamily
              font.pixelSize: Style.font.bodySmall
              elide: Text.ElideRight
              renderType: Text.NativeRendering
            }

            Row {
              id: rightGroup
              anchors.right: parent.right
              anchors.rightMargin: Style.space(6)
              anchors.verticalCenter: parent.verticalCenter
              spacing: Style.space(4)

              Text {
                anchors.verticalCenter: parent.verticalCenter
                textFormat: Text.PlainText
                text: sensorDelegate.readingValue
                color: sensorDelegate.expanded ? groupCard.accent : page.fg
                font.family: page.monoFamily
                font.pixelSize: Style.font.bodySmall
                renderType: Text.NativeRendering
              }

              Text {
                anchors.verticalCenter: parent.verticalCenter
                textFormat: Text.PlainText
                text: sensorDelegate.expanded ? "▾" : "▸"
                color: page.muted
                font.family: page.fontFamily
                font.pixelSize: Style.font.caption
                renderType: Text.NativeRendering
              }
            }

            MouseArea {
              id: mouse
              anchors.fill: parent
              hoverEnabled: true
              cursorShape: Qt.PointingHandCursor
              onClicked: if (page.hostWidget) page.hostWidget.toggleSensor(sensorDelegate.readingId)
            }
          }

          Charts.LineChart {
            visible: sensorDelegate.expanded
            width: parent.width
            height: Style.spaceReal(48)
            series: Model.list(sensorDelegate.modelData ? sensorDelegate.modelData.history : [])
            color: groupCard.accent
            maxValue: sensorDelegate.chartMax
            fill: true
            fillOpacity: 0.22
            borderColor: page.cardBorder
          }
        }
      }
    }
  }
}
