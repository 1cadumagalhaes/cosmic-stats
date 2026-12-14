import QtQuick
import qs.Commons

// Donut ring with a centered preformatted value and caption. Optional
// secondary overlay draws a subset percentage inside the primary arc.
Item {
  id: root

  property real pct: 0
  property real secondaryPct: 0
  property color color: Commons.Color.accent
  property color secondaryColor: "transparent"
  property color trackColor: "transparent"
  property real strokeWidth: 8
  property string centerValue: ""
  property string centerLabel: ""
  property color foreground: Commons.Color.popups.text
  property string fontFamily: Style.font.family
  property string monoFamily: "monospace"
  property int valuePixelSize: 15
  property int labelPixelSize: 9

  onPctChanged: canvas.requestPaint()
  onSecondaryPctChanged: canvas.requestPaint()
  onColorChanged: canvas.requestPaint()
  onSecondaryColorChanged: canvas.requestPaint()
  onTrackColorChanged: canvas.requestPaint()
  onStrokeWidthChanged: canvas.requestPaint()
  onVisibleChanged: if (visible) canvas.requestPaint()
  onWidthChanged: canvas.requestPaint()
  onHeightChanged: canvas.requestPaint()

  Canvas {
    id: canvas
    anchors.fill: parent
    antialiasing: true
    renderStrategy: Canvas.Cooperative

    onPaint: {
      var ctx = getContext("2d")
      ctx.reset()
      var w = width
      var h = height
      if (w <= 0 || h <= 0) return
      var sw = Math.max(1, Math.min(Number(root.strokeWidth) || 8, Math.min(w, h) * 0.45))
      var cx = w / 2
      var cy = h / 2
      var r = Math.max(1, (Math.min(w, h) - sw) / 2)

      ctx.lineWidth = sw
      ctx.lineCap = "round"

      ctx.beginPath()
      ctx.arc(cx, cy, r, 0, Math.PI * 2)
      ctx.strokeStyle = root.trackColor
      ctx.lineCap = "butt"
      ctx.stroke()

      var primary = Number(root.pct)
      if (!isFinite(primary)) primary = 0
      primary = Math.max(0, Math.min(100, primary))
      if (primary > 0.05) {
        ctx.beginPath()
        ctx.arc(cx, cy, r, -Math.PI / 2, -Math.PI / 2 + (primary / 100) * Math.PI * 2)
        ctx.strokeStyle = root.color
        ctx.lineCap = "round"
        ctx.stroke()
      }

      var secondary = Number(root.secondaryPct)
      if (!isFinite(secondary)) secondary = 0
      secondary = Math.max(0, Math.min(primary, secondary))
      if (secondary > 0.05) {
        ctx.beginPath()
        ctx.arc(cx, cy, r, -Math.PI / 2, -Math.PI / 2 + (secondary / 100) * Math.PI * 2)
        ctx.strokeStyle = root.secondaryColor
        ctx.lineCap = "round"
        ctx.stroke()
      }
    }
  }

  Column {
    anchors.centerIn: parent
    spacing: 1
    width: Math.max(1, root.width - root.strokeWidth * 2 - Style.space(4))

    Text {
      width: parent.width
      horizontalAlignment: Text.AlignHCenter
      textFormat: Text.PlainText
      text: root.centerValue
      color: root.foreground
      font.family: root.monoFamily
      font.pixelSize: root.valuePixelSize
      elide: Text.ElideRight
    }

    Text {
      visible: root.centerLabel !== ""
      width: parent.width
      horizontalAlignment: Text.AlignHCenter
      textFormat: Text.PlainText
      text: root.centerLabel
      color: Util.alpha(root.foreground, 0.62)
      font.family: root.fontFamily
      font.pixelSize: root.labelPixelSize
      elide: Text.ElideRight
    }
  }
}
