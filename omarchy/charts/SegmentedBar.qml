import QtQuick

// Horizontal rounded breakdown bar. Segments are [{ value: 0..100, color }]
// drawn left to right, clipped to the rounded track.
Item {
  id: root

  property var segments: []
  property color trackColor: "transparent"

  onSegmentsChanged: canvas.requestPaint()
  onTrackColorChanged: canvas.requestPaint()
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
      var r = Math.max(1, Math.min(6, h * 0.5))

      function roundRect(x, y, width, height, radius) {
        var rr = Math.max(0, Math.min(radius, width * 0.5, height * 0.5))
        ctx.beginPath()
        ctx.moveTo(x + rr, y)
        ctx.lineTo(x + width - rr, y)
        ctx.quadraticCurveTo(x + width, y, x + width, y + rr)
        ctx.lineTo(x + width, y + height - rr)
        ctx.quadraticCurveTo(x + width, y + height, x + width - rr, y + height)
        ctx.lineTo(x + rr, y + height)
        ctx.quadraticCurveTo(x, y + height, x, y + height - rr)
        ctx.lineTo(x, y + rr)
        ctx.quadraticCurveTo(x, y, x + rr, y)
        ctx.closePath()
      }

      roundRect(0, 0, w, h, r)
      ctx.fillStyle = root.trackColor
      ctx.fill()

      ctx.save()
      roundRect(0, 0, w, h, r)
      ctx.clip()

      var cursor = 0
      var segments = root.segments || []
      for (var i = 0; i < segments.length; i++) {
        if (cursor >= w) break
        var seg = segments[i]
        var pct = Number(seg ? seg.value : 0)
        if (!isFinite(pct)) pct = 0
        pct = Math.max(0, Math.min(100, pct))
        if (pct <= 0.05) continue
        var segW = Math.max(0, Math.min(w - cursor, (pct / 100) * w))
        if (segW <= 0.05) continue
        ctx.fillStyle = seg.color
        ctx.fillRect(cursor, 0, segW, h)
        cursor += segW
      }
      ctx.restore()
    }
  }
}
