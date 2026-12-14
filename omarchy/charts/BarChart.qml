import QtQuick

// Vertical bar chart for per-core CPU or single-module utilization bars.
// Values are percentages in 0..100; each slot draws a track and a bottom fill.
Item {
  id: root

  property var bars: []
  property color fillColor: "white"
  property color trackColor: "transparent"
  property color borderColor: "transparent"

  onBarsChanged: canvas.requestPaint()
  onFillColorChanged: canvas.requestPaint()
  onTrackColorChanged: canvas.requestPaint()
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
      var y0 = hasBorder ? 1.5 : 0.5
      var iw = Math.max(1, w - (hasBorder ? 3 : 1))
      var ih = Math.max(1, h - (hasBorder ? 3 : 1))

      function roundRect(x, y, width, height, radius) {
        var r = Math.max(0, Math.min(radius, width * 0.5, height * 0.5))
        ctx.beginPath()
        ctx.moveTo(x + r, y)
        ctx.lineTo(x + width - r, y)
        ctx.quadraticCurveTo(x + width, y, x + width, y + r)
        ctx.lineTo(x + width, y + height - r)
        ctx.quadraticCurveTo(x + width, y + height, x + width - r, y + height)
        ctx.lineTo(x + r, y + height)
        ctx.quadraticCurveTo(x, y + height, x, y + height - r)
        ctx.lineTo(x, y + r)
        ctx.quadraticCurveTo(x, y, x + r, y)
        ctx.closePath()
      }

      var values = root.bars || []
      if (values.length === 0) {
        var tr = Math.max(0.5, Math.min(1.5, iw * 0.5))
        roundRect(x0, y0, iw, ih, tr)
        ctx.fillStyle = root.trackColor
        ctx.fill()
      } else {
        var n = values.length
        var slot = iw / n
        var barW
        if (slot < 2.5) {
          barW = Math.max(0.5, slot)
        } else {
          var gap = n <= 1 ? 0 : (n <= 8 ? 1.4 : 0.8)
          barW = Math.max(1.0, (iw - gap * (n - 1)) / n)
        }
        var step = n > 1 ? (iw - barW) / (n - 1) : 0
        var r = Math.max(0.4, Math.min(2.0, barW * 0.25))

        for (var i = 0; i < n; i++) {
          var bx = x0 + i * step
          roundRect(bx, y0, barW, ih, r)
          ctx.fillStyle = root.trackColor
          ctx.fill()

          var pct = Number(values[i])
          if (!isFinite(pct)) pct = 0
          pct = Math.max(0, Math.min(100, pct))
          if (pct > 0.1) {
            var bh = Math.max(1.2, Math.min(ih, (pct / 100) * ih))
            var by = y0 + ih - bh
            roundRect(bx, by, barW, bh, Math.min(r, bh * 0.5))
            ctx.fillStyle = root.fillColor
            ctx.fill()
          }
        }
      }

      if (hasBorder) {
        ctx.strokeStyle = root.borderColor
        ctx.lineWidth = 1
        ctx.strokeRect(0.5, 0.5, Math.max(0.5, w - 1), Math.max(0.5, h - 1))
      }
    }
  }
}
