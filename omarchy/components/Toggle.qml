import QtQuick
import qs.Commons
import qs.Commons as Commons

Rectangle {
  id: root

  property bool checked: false
  property color foreground: Commons.Color.popups.text
  property color accent: Commons.Color.accent
  property color knobColor: Commons.Color.popups.background
  signal toggled(bool value)

  implicitWidth: Style.space(32)
  implicitHeight: Style.space(18)
  width: implicitWidth
  height: implicitHeight
  radius: height / 2
  color: checked ? accent : Util.alpha(foreground, 0.18)

  Rectangle {
    width: Style.space(14)
    height: width
    radius: width / 2
    anchors.verticalCenter: parent.verticalCenter
    x: root.checked ? parent.width - width - Style.space(2) : Style.space(2)
    color: root.checked ? root.knobColor : root.foreground
    Behavior on x { NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
  }

  MouseArea {
    anchors.fill: parent
    cursorShape: Qt.PointingHandCursor
    onClicked: root.toggled(!root.checked)
  }
}
