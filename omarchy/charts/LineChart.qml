import QtQuick

// Line + area chart (primary series with optional secondary overlay), matching
// the cosmic-stats popup/bar history charts. Oldest sample first.
Item {
  id: root

  property var series: []
  property var secondary: []
  property color color: "white"
  property color secondaryColor: "transparent"
  property real maxValue: 100
  property bool fill: true
  property real fillOpacity: 0.22
  property color borderColor: "transparent"

  onSeriesChanged: canvas.requestPaint()
  onSecondaryChanged: canvas.requestPaint()
  onColorChanged: canvas.requestPaint()
  onSecondaryColorChanged: canvas.requestPaint()
  onMaxValueChanged: canvas.requestPaint()
  onFillChanged: canvas.requestPaint()
  onFillOpacityChanged: canvas.requestPaint()
  onBorderColorChanged: canvas.requestPaint()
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
      var ih = Math.max(1, h - (hasBorder ? 3 : 2))
      var top = Number(root.maxValue)
      if (!isFinite(top) || top <= 0) top = 100

      function clean(value) {
        var n = Number(value)
        return isFinite(n) && n > 0 ? n : 0
      }

      function drawSeries(values, stroke, fillAlpha, strokeWidth) {
        if (!values || values.length === 0) return
        var pts = []
        if (values.length === 1) {
          var norm = Math.max(0, Math.min(1, clean(values[0]) / top))
          var y = y0 + ih - norm * ih
          pts.push({ x: x0, y: y })
          pts.push({ x: x0 + iw, y: y })
        } else {
          var denom = values.length - 1
          for (var i = 0; i < values.length; i++) {
            var n = Math.max(0, Math.min(1, clean(values[i]) / top))
            pts.push({ x: x0 + (i / denom) * iw, y: y0 + ih - n * ih })
          }
        }

        if (fillAlpha > 0 && stroke.a > 0) {
          ctx.beginPath()
          ctx.moveTo(x0, y0 + ih)
          for (var a = 0; a < pts.length; a++) ctx.lineTo(pts[a].x, pts[a].y)
          ctx.lineTo(pts[pts.length - 1].x, y0 + ih)
          ctx.closePath()
          ctx.fillStyle = Qt.rgba(stroke.r, stroke.g, stroke.b, Math.max(0, Math.min(1, fillAlpha * stroke.a)))
          ctx.fill()
        }

        ctx.beginPath()
        for (var b = 0; b < pts.length; b++) {
          if (b === 0) ctx.moveTo(pts[b].x, pts[b].y)
          else ctx.lineTo(pts[b].x, pts[b].y)
        }
        ctx.strokeStyle = stroke
        ctx.lineWidth = strokeWidth
        ctx.lineCap = "round"
        ctx.lineJoin = "round"
        ctx.stroke()
      }

      drawSeries(root.series, root.color, root.fill ? root.fillOpacity : 0, 1.35)
      if (root.secondary && root.secondary.length > 0) {
        drawSeries(root.secondary, root.secondaryColor, root.fill ? root.fillOpacity * 0.65 : 0, 1.15)
      }

      if (hasBorder) {
        ctx.strokeStyle = root.borderColor
        ctx.lineWidth = 1
        ctx.strokeRect(0.5, 0.5, Math.max(0.5, w - 1), Math.max(0.5, h - 1))
      }
    }
  }
}
