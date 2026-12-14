import QtQuick
import qs.Commons
import qs.Commons as Commons

// Grouped surface: faint foreground-tinted fill, hairline border, rounded
// corners. Mirrors the cosmic-stats popup card styling.
Rectangle {
  id: root

  property color foreground: Commons.Color.popups.text
  property real padding: Style.space(10)
  property real spacing: Style.space(6)
  default property alias content: column.data

  width: parent ? parent.width : implicitWidth
  implicitHeight: column.implicitHeight + padding * 2
  height: implicitHeight
  radius: Style.cornerRadius > 0 ? Style.cornerRadius : Math.round(Style.spaceReal(10))
  color: Util.alpha(foreground, 0.045)
  border.width: 1
  border.color: Util.alpha(foreground, 0.09)

  Column {
    id: column
    anchors.fill: parent
    anchors.margins: root.padding
    spacing: root.spacing
  }
}
