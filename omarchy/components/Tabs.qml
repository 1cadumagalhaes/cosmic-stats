import QtQuick
import qs.Commons
import qs.Commons as Commons
import "../Model.js" as Model

// Segmented tab strip across the top of the panel. Settings is the last tab.
Item {
  id: root

  property var tabs: []
  property string current: ""
  property color foreground: Commons.Color.popups.text
  property string fontFamily: Style.font.family
  signal activated(string id)

  readonly property int count: Array.isArray(tabs) ? tabs.length : 0
  readonly property real slotWidth: count > 0 ? width / count : width

  width: parent ? parent.width : implicitWidth
  implicitHeight: pillHeight
  height: implicitHeight
  readonly property real pillHeight: Style.space(28)
  readonly property real labelSize: Style.font.caption

  function tabLabel(id) {
    if (String(id) === "settings") return "Settings"
    return Model.moduleDef(id).tab
  }

  Repeater {
    model: root.count

    delegate: Item {
      id: slot
      required property int index
      readonly property string tabId: String(root.tabs[index] || "")
      readonly property bool active: root.current === tabId
      readonly property bool hot: mouse.containsMouse

      x: index * root.slotWidth
      width: root.slotWidth
      height: root.height

      Rectangle {
        anchors.centerIn: parent
        width: Math.max(Style.space(24), root.slotWidth - Style.space(4))
        height: root.pillHeight
        radius: 6
        color: slot.active
          ? Style.selectedFillFor(root.foreground, Commons.Color.accent)
          : (slot.hot ? Style.hoverFillFor(root.foreground, Commons.Color.accent) : "transparent")
        border.width: slot.active ? 1 : 0
        border.color: Util.alpha(Commons.Color.accent, 0.45)
        Behavior on color { ColorAnimation { duration: 90 } }
      }

      Text {
        anchors.centerIn: parent
        width: Math.max(1, root.slotWidth - Style.space(6))
        horizontalAlignment: Text.AlignHCenter
        textFormat: Text.PlainText
        text: root.tabLabel(slot.tabId)
        elide: Text.ElideRight
        color: root.foreground
        opacity: slot.active || slot.hot ? 1 : 0.72
        font.family: root.fontFamily
        font.pixelSize: root.labelSize
        font.bold: true
        renderType: Text.NativeRendering
      }

      MouseArea {
        id: mouse
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: root.activated(slot.tabId)
      }
    }
  }
}
