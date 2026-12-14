import QtQuick
import qs.Commons
import qs.Commons as Commons

Text {
  id: root
  property color foreground: Commons.Color.popups.text
  property string fontFamily: Style.font.family

  textFormat: Text.PlainText
  color: foreground
  font.family: fontFamily
  font.pixelSize: Style.font.bodySmall
  font.bold: true
  renderType: Text.NativeRendering
}
