import QtQuick
import qs.Commons
import qs.Commons as Commons

Rectangle {
  id: root

  property string label: ""
  property string value: "--"
  property color foreground: Commons.Color.popups.text
  property string fontFamily: Style.font.family
  property string monoFamily: "monospace"

  implicitWidth: chipColumn.implicitWidth + Style.space(12)
  implicitHeight: chipColumn.implicitHeight + Style.space(10)
  width: implicitWidth
  height: implicitHeight
  radius: 6
  color: Util.alpha(foreground, 0.12)

  Column {
    id: chipColumn
    anchors.centerIn: parent
    spacing: 1

    Text {
      anchors.horizontalCenter: parent.horizontalCenter
      textFormat: Text.PlainText
      text: root.label
      color: Util.alpha(root.foreground, 0.62)
      font.family: root.fontFamily
      font.pixelSize: Style.font.caption
      renderType: Text.NativeRendering
    }

    Text {
      anchors.horizontalCenter: parent.horizontalCenter
      textFormat: Text.PlainText
      text: root.value
      color: root.foreground
      font.family: root.monoFamily
      font.pixelSize: Style.font.body
      renderType: Text.NativeRendering
    }
  }
}
