import QtQuick
import qs.Commons
import qs.Commons as Commons

// Left label / right monospace value row, with an optional colored dot.
Item {
  id: root

  property string label: ""
  property string value: ""
  property color foreground: Commons.Color.popups.text
  property string fontFamily: Style.font.family
  property string monoFamily: "monospace"
  property bool labelMuted: true
  property bool valueMuted: false
  property bool showDot: false
  property color dotColor: "transparent"

  width: parent ? parent.width : implicitWidth
  implicitHeight: Math.max(labelText.implicitHeight, valueText.implicitHeight, showDot ? Style.space(8) : 0)
  height: implicitHeight

  Rectangle {
    id: dot
    visible: root.showDot
    anchors.left: parent.left
    anchors.verticalCenter: parent.verticalCenter
    width: Style.space(7)
    height: width
    radius: width / 2
    color: root.dotColor
  }

  Text {
    id: valueText
    anchors.right: parent.right
    anchors.verticalCenter: parent.verticalCenter
    width: Math.min(Math.ceil(implicitWidth),
      Math.max(Style.space(24), (root.parent ? root.parent.width : 100) * 0.62))
    horizontalAlignment: Text.AlignRight
    textFormat: Text.PlainText
    text: root.value
    color: root.valueMuted ? Util.alpha(root.foreground, 0.62) : root.foreground
    font.family: root.monoFamily
    font.pixelSize: Style.font.bodySmall
    elide: Text.ElideRight
    renderType: Text.NativeRendering
  }

  Text {
    id: labelText
    anchors.left: root.showDot ? dot.right : parent.left
    anchors.leftMargin: root.showDot ? Style.space(6) : 0
    anchors.right: valueText.left
    anchors.rightMargin: Style.space(8)
    anchors.verticalCenter: parent.verticalCenter
    textFormat: Text.PlainText
    text: root.label
    color: root.labelMuted ? Util.alpha(root.foreground, 0.62) : root.foreground
    font.family: root.fontFamily
    font.pixelSize: Style.font.bodySmall
    elide: Text.ElideRight
    renderType: Text.NativeRendering
  }
}
