import QtQuick
import qs.Commons
import qs.Commons as Commons

Rectangle {
  id: root

  property string text: ""
  property bool selected: false
  property bool enabled: true
  property color foreground: Commons.Color.popups.text
  property color accent: Commons.Color.accent
  property string fontFamily: Style.font.family
  property string monoFamily: fontFamily
  property bool mono: false
  property bool bold: false
  property real fontSize: Style.font.bodySmall
  property real horizontalPadding: Style.space(8)
  property real verticalPadding: Style.space(4)
  signal clicked()

  readonly property bool hovered: mouseArea.containsMouse

  implicitWidth: label.implicitWidth + horizontalPadding * 2
  implicitHeight: label.implicitHeight + verticalPadding * 2
  width: implicitWidth
  height: implicitHeight
  radius: 6
  opacity: enabled ? 1 : 0.45
  color: {
    if (selected) return Util.alpha(accent, hovered ? 0.28 : 0.20)
    if (hovered) return Util.alpha(foreground, 0.16)
    return Util.alpha(foreground, 0.12)
  }
  border.width: selected ? 1 : 0
  border.color: Util.alpha(accent, 0.45)

  Text {
    id: label
    anchors.centerIn: parent
    textFormat: Text.PlainText
    text: root.text
    color: root.foreground
    font.family: root.mono ? root.monoFamily : root.fontFamily
    font.pixelSize: root.fontSize
    font.bold: root.bold
    renderType: Text.NativeRendering
  }

  MouseArea {
    id: mouseArea
    anchors.fill: parent
    hoverEnabled: true
    enabled: root.enabled
    cursorShape: root.enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
    onClicked: root.clicked()
  }
}
