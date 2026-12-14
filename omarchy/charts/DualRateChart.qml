import QtQuick

// Mirrored rate chart: topValues grows upward from the midline, bottomValues
// grows downward. Used for network up/down, disk read/write and device activity.
Item {
  id: root

  property var topValues: []
  property var bottomValues: []
  property color topColor: "white"
  property color bottomColor: "white"
  property color borderColor: "transparent"
  property real floor: 1024

  onTopValuesChanged: canvas.requestPaint()
  onBottomValuesChanged: canvas.requestPaint()
  onTopColorChanged: canvas.requestPaint()
  onBottomColorChanged: canvas.requestPaint()
  onBorderColorChanged: canvas.requestPaint()
  onFloorChanged: canvas.requestPaint()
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

      var hasBorder = root.borderColor !== undefined && root.borderColor.a > 0
      var x0 = hasBorder ? 1.5 : 0.5
      var y0 = hasBorder ? 1.5 : 1.0
      var iw = Math.max(1, w - (hasBorder ? 3 : 1))
      var ih = Math.max(2, h - (hasBorder ? 3 : 2))
      var cy = y0 + ih * 0.5
      var half = Math.max(0.5, ih * 0.5 - 0.5)
      var peak = Math.max(1024, Number(root.floor) || 1024)
      var top = root.topValues || []
      var bottom = root.bottomValues || []
      for (var i = 0; i < top.length; i++) {
        var tv = Number(top[i])
        if (isFinite(tv) && tv > peak) peak = tv
      }
      for (var j = 0; j < bottom.length; j++) {
        var bv = Number(bottom[j])
        if (isFinite(bv) && bv > peak) peak = bv
      }

      ctx.beginPath()
      ctx.moveTo(x0, cy)
      ctx.lineTo(x0 + iw, cy)
      ctx.strokeStyle = hasBorder ? root.borderColor : root.topColor
      ctx.globalAlpha = 0.22
      ctx.lineWidth = 0.75
      ctx.stroke()
      ctx.globalAlpha = 1

      function clean(value) {
        var n = Number(value)
        return isFinite(n) && n > 0 ? n : 0
      }

      function drawHalf(values, stroke, upward) {
        if (!values || values.length === 0) return
        var pts = []
        if (values.length === 1) {
          var norm = Math.max(0, Math.min(1, clean(values[0]) / peak))
          var y = upward ? cy - norm * half : cy + norm * half
          pts.push({ x: x0, y: y })
          pts.push({ x: x0 + iw, y: y })
        } else {
          var denom = values.length - 1
          for (var k = 0; k < values.length; k++) {
            var n = Math.max(0, Math.min(1, clean(values[k]) / peak))
            pts.push({
              x: x0 + (k / denom) * iw,
              y: upward ? cy - n * half : cy + n * half
            })
          }
        }

        ctx.beginPath()
        ctx.moveTo(x0, cy)
        for (var a = 0; a < pts.length; a++) ctx.lineTo(pts[a].x, pts[a].y)
        ctx.lineTo(pts[pts.length - 1].x, cy)
        ctx.closePath()
        ctx.fillStyle = Qt.rgba(stroke.r, stroke.g, stroke.b, Math.max(0, Math.min(1, 0.24 * stroke.a)))
        ctx.fill()

        ctx.beginPath()
        for (var b = 0; b < pts.length; b++) {
          if (b === 0) ctx.moveTo(pts[b].x, pts[b].y)
          else ctx.lineTo(pts[b].x, pts[b].y)
        }
        ctx.strokeStyle = stroke
        ctx.lineWidth = 1.2
        ctx.lineCap = "round"
        ctx.lineJoin = "round"
        ctx.stroke()
      }

      drawHalf(top, root.topColor, true)
      drawHalf(bottom, root.bottomColor, false)

      if (hasBorder) {
        ctx.strokeStyle = root.borderColor
        ctx.lineWidth = 1
        ctx.strokeRect(0.5, 0.5, Math.max(0.5, w - 1), Math.max(0.5, h - 1))
      }
    }
  }
}
