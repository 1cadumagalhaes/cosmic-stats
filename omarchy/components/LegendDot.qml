import QtQuick
import qs.Commons
import qs.Commons as Commons

Row {
  id: root

  property string label: ""
  property color dotColor: "white"
  property color foreground: Commons.Color.popups.text
  property string fontFamily: Style.font.family

  spacing: Style.space(4)
  width: implicitWidth
  height: implicitHeight

  Rectangle {
    anchors.verticalCenter: parent.verticalCenter
    width: Style.space(6.5)
    height: width
    radius: width / 2
    color: root.dotColor
  }

  Text {
    anchors.verticalCenter: parent.verticalCenter
    textFormat: Text.PlainText
    text: root.label
    color: Util.alpha(root.foreground, 0.62)
    font.family: root.fontFamily
    font.pixelSize: Style.font.caption
    renderType: Text.NativeRendering
  }
}
