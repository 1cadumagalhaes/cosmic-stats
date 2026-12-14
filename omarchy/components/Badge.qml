import QtQuick
import qs.Commons
import qs.Commons as Commons

Rectangle {
  id: root

  property string text: ""
  property color color: Commons.Color.popups.text
  property string monoFamily: "monospace"

  implicitWidth: label.implicitWidth + Style.space(12)
  implicitHeight: label.implicitHeight + Style.space(4)
  width: implicitWidth
  height: implicitHeight
  radius: 5
  color: Util.alpha(color, 0.14)
  border.width: 1
  border.color: Util.alpha(color, 0.28)

  Text {
    id: label
    anchors.centerIn: parent
    textFormat: Text.PlainText
    text: root.text
    color: root.color
    font.family: root.monoFamily
    font.pixelSize: Style.font.caption
    renderType: Text.NativeRendering
  }
}
