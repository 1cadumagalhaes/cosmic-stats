import QtQuick
import qs.Commons
import qs.Commons as Commons
import qs.Ui
import "../Model.js" as Model
import "../charts" as Charts

// One module's bar readout. All styles from cosmic-stats panel.rs are rendered
// from the sampler's preformatted `bar` object and history arrays.
WidgetButton {
  id: root

  property string moduleId: "cpu"
  property var snapshot: ({})
  property bool ready: false
  property string style: "Mini"
  property bool showLabel: true
  property bool perCoreBars: true
  property string diskMiniMetric: "Usage"
  property string colorMode: "Monochrome"
  property bool highLoadAccent: true
  property string monoFamily: "monospace"

  signal activated(string id)

  readonly property var snap: snapshot && typeof snapshot === "object" ? snapshot : ({})
  readonly property var barData: snap.bar && typeof snap.bar === "object" ? snap.bar : ({})
  readonly property var cpu: snap.cpu || ({})
  readonly property var memory: snap.memory || ({})
  readonly property var gpu: snap.gpu || ({})
  readonly property var disk: snap.disk || ({})
  readonly property var network: snap.network || ({})
  readonly property var sensors: snap.sensors || ({})

  readonly property color mutedColor: Util.alpha(root.foreground, 0.62)
  readonly property color subtleColor: Util.alpha(root.foreground, 0.30)
  readonly property color trackColor: Util.alpha(root.foreground, 0.12)
  readonly property bool isDark: Commons.Color.background.hslLightness < 0.5

  readonly property bool gpuUnavailable: root.moduleId === "gpu" && root.ready
    && !(root.barData.gpu && root.barData.gpu.available)
  readonly property bool fallbackToMini: !root.ready || root.style === "Mini" || root.gpuUnavailable
  readonly property bool showMiniBlock: root.fallbackToMini || root.style === "MiniChart"
  readonly property bool showChart: !root.fallbackToMini
    && (root.style === "MiniChart" || root.style === "LineChart" || root.style === "BarChart")
  readonly property bool showIoTwoRow: !root.fallbackToMini && root.style === "IoTwoRow"
    && (root.moduleId === "network" || root.moduleId === "disk")
  readonly property bool showStyleLabel: !root.fallbackToMini && root.showLabel
    && (root.style === "LineChart" || root.style === "BarChart" || root.style === "IoTwoRow")

  function modulePct() {
    var bar = root.barData
    switch (root.moduleId) {
      case "cpu": return Model.num(bar.cpu ? bar.cpu.percent : 0)
      case "ram": return Model.num(bar.ram ? bar.ram.percent : 0)
      case "gpu": return Model.num(bar.gpu ? bar.gpu.percent : 0)
      case "disk": {
        var d = bar.disk || {}
        if (root.diskMiniMetric === "Throughput") {
          return Model.num(d.throughputPercent !== undefined ? d.throughputPercent : d.percent)
        }
        return Model.num(d.percent)
      }
      case "network": return Model.num(bar.network ? bar.network.percent : 0)
      case "sensors": return Model.num(bar.sensors ? bar.sensors.percent : 0)
    }
    return 0
  }

  readonly property real pct: modulePct()

  // Chart/cycle hue without the muted override that only the value text uses.
  readonly property color seriesColor: Model.moduleColor(
    root.moduleId, root.pct, root.colorMode, root.highLoadAccent, root.foreground)
  readonly property color secondaryColor: Model.secondarySeriesColor(
    root.moduleId, root.colorMode, root.mutedColor)

  readonly property color valueColor: {
    if (!root.ready) return root.mutedColor
    var bar = root.barData
    if (root.moduleId === "gpu" && !(bar.gpu && bar.gpu.available)) return root.mutedColor
    if (root.moduleId === "disk" && root.diskMiniMetric === "Throughput"
        && bar.disk && bar.disk.throughputMuted) return root.mutedColor
    if (root.moduleId === "network" && bar.network && bar.network.muted) return root.mutedColor
    if (root.moduleId === "sensors" && bar.sensors && bar.sensors.available === false) return root.mutedColor
    return root.seriesColor
  }

  function readoutValue() {
    if (!root.ready) return "--"
    var bar = root.barData
    switch (root.moduleId) {
      case "cpu": return bar.cpu && bar.cpu.value !== undefined ? String(bar.cpu.value) : "--"
      case "ram": return bar.ram && bar.ram.value !== undefined ? String(bar.ram.value) : "--"
      case "gpu": return bar.gpu && bar.gpu.value !== undefined ? String(bar.gpu.value) : "--"
      case "disk": {
        var d = bar.disk || {}
        if (root.diskMiniMetric === "Throughput") {
          return d.throughput !== undefined ? String(d.throughput) : "--"
        }
        if (d.usage !== undefined) return String(d.usage)
        return d.value !== undefined ? String(d.value) : "--"
      }
      case "network": return bar.network && bar.network.value !== undefined ? String(bar.network.value) : "--"
      case "sensors": return bar.sensors && bar.sensors.value !== undefined ? String(bar.sensors.value) : "--"
    }
    return "--"
  }

  readonly property string readoutText: readoutValue()

  readonly property real minValueWidth: {
    var base = 36
    switch (root.moduleId) {
      case "gpu": base = root.barData.gpu && root.barData.gpu.available ? 36 : 34; break
      case "disk": base = root.diskMiniMetric === "Throughput" ? 44 : 36; break
      case "network": base = 44; break
      case "sensors":
        base = root.barData.sensors && root.barData.sensors.available !== false ? 42 : 34
        break
    }
    return Style.spaceReal(base)
  }

  readonly property bool isDualModule: root.moduleId === "disk" || root.moduleId === "network"

  function hottestSensorHistory() {
    var readings = Model.list(root.sensors.readings)
    var best = null
    var bestValue = -Infinity
    for (var i = 0; i < readings.length; i++) {
      var reading = readings[i]
      if (!reading) continue
      var kind = String(reading.kind || "")
      if (kind !== "CpuTemp" && kind !== "GpuTemp" && kind !== "DiskTemp") continue
      var value = Model.num(reading.value, -Infinity)
      if (value > bestValue) {
        bestValue = value
        best = reading
      }
    }
    return best ? Model.list(best.history) : []
  }

  readonly property var primarySeries: {
    switch (root.moduleId) {
      case "cpu": return Model.list(root.cpu.history)
      case "ram": return Model.list(root.memory.history)
      case "gpu": return Model.list(root.gpu.history)
      case "sensors": return root.hottestSensorHistory()
    }
    return []
  }

  readonly property var secondarySeries: {
    if (root.moduleId === "cpu") return Model.list(root.cpu.systemHistory)
    if (root.moduleId === "ram") return Model.list(root.memory.swapHistory)
    return []
  }

  readonly property var dualTop: root.moduleId === "network"
    ? Model.list(root.network.txHistory)
    : Model.list(root.disk.readHistory)
  readonly property var dualBottom: root.moduleId === "network"
    ? Model.list(root.network.rxHistory)
    : Model.list(root.disk.writeHistory)
  readonly property color dualTopColor: root.moduleId === "network" ? root.secondaryColor : root.seriesColor
  readonly property color dualBottomColor: root.moduleId === "network" ? root.seriesColor : root.secondaryColor

  readonly property var barChartBars: {
    if (root.moduleId === "cpu" && root.perCoreBars) return Model.list(root.cpu.perCorePct)
    return [root.pct]
  }
  readonly property int coreCount: Model.list(root.cpu.perCorePct).length
  readonly property bool chartIsBar: root.style === "BarChart"

  readonly property real chartHeight: {
    var factor = root.style === "MiniChart" ? 0.52 : 0.56
    var lo = Style.spaceReal(root.style === "MiniChart" ? 14 : 15)
    var hi = Style.spaceReal(root.style === "MiniChart" ? 22 : 24)
    return Math.max(lo, Math.min(hi, root.barSize * factor))
  }
  readonly property real chartWidth: {
    if (root.style === "MiniChart") return Style.spaceReal(30)
    if (root.style === "BarChart") {
      if (root.moduleId === "cpu" && root.perCoreBars) {
        var cores = Math.max(1, root.coreCount)
        return Math.max(Style.spaceReal(24), Math.min(Style.spaceReal(52), cores * Style.spaceReal(3.5)))
      }
      return Style.spaceReal(12)
    }
    return Math.max(Style.spaceReal(32), Math.min(Style.spaceReal(44), root.chartHeight * 1.85))
  }
  readonly property real activeChartWidth: root.chartIsBar ? root.chartWidth : root.chartWidth

  readonly property real ioValueWidth: Style.spaceReal(root.moduleId === "disk" ? 54 : 40)

  readonly property string ioTopText: {
    if (!root.ready) return "--"
    if (root.moduleId === "network") {
      var net = root.barData.network || {}
      return net.rx !== undefined ? String(net.rx) : "--"
    }
    return Model.textOf(root.disk, "read")
  }
  readonly property string ioBottomText: {
    if (!root.ready) return "--"
    if (root.moduleId === "network") {
      var net = root.barData.network || {}
      return net.tx !== undefined ? String(net.tx) : "--"
    }
    return Model.textOf(root.disk, "write")
  }
  readonly property color ioTopColor: {
    if (!root.ready) return root.mutedColor
    if (root.moduleId === "network") {
      return Model.num(root.network.rxBps) < 1024 ? root.mutedColor : root.seriesColor
    }
    return Model.num(root.disk.readBps) < 1024 ? root.mutedColor : root.seriesColor
  }
  readonly property color ioBottomColor: {
    if (!root.ready) return root.mutedColor
    if (root.moduleId === "network") {
      return Model.num(root.network.txBps) < 1024 ? root.mutedColor : root.secondaryColor
    }
    return Model.num(root.disk.writeBps) < 1024 ? root.mutedColor : root.secondaryColor
  }

  tooltipText: {
    if (!root.ready) return Model.moduleDef(root.moduleId).label + " · starting sampler…"
    var s = root.snap
    switch (root.moduleId) {
      case "cpu":
        return "CPU " + Model.textOf(s.cpu, "usage") + " · " + Model.textOf(s.cpu, "freq")
          + " · " + Model.textOf(s.cpu, "temp")
      case "ram":
        return "Memory " + Model.textOf(s.memory, "usage") + " · " + Model.textOf(s.memory, "usedOfTotal")
      case "gpu":
        if (!(root.barData.gpu && root.barData.gpu.available)) return "GPU · N/A"
        return "GPU " + Model.textOf(s.gpu, "usage") + " · VRAM " + Model.textOf(s.gpu, "memUsedOfTotal")
          + " · " + Model.textOf(s.gpu, "temp")
      case "disk":
        return "Disk " + Model.textOf(s.disk, "usage") + " · R " + Model.textOf(s.disk, "read")
          + " · W " + Model.textOf(s.disk, "write")
      case "network":
        return "Network " + Model.textOf(s.network, "rx") + " ↓ · " + Model.textOf(s.network, "tx") + " ↑"
      case "sensors":
        return "Sensors " + Model.textOf(s.sensors, "maxTemp")
    }
    return Model.moduleDef(root.moduleId).label
  }

  readonly property real cellWidth: Math.max(Style.spaceReal(12), root.barSize - Style.spaceReal(8))

  text: " "
  labelVisible: false
  hasVisualContent: true
  horizontalMargin: root.vertical ? 2 : 4
  fixedWidth: root.vertical ? root.barSize : contentRow.implicitWidth + scaledHorizontalMargin * 2
  fixedHeight: root.vertical ? vbox.implicitHeight + Style.space(8) : -1
  tooltipText: root.tooltipText

  onPressed: function(button) {
    if (button === Qt.LeftButton) root.activated(root.moduleId)
  }

  HoverHandler {
    id: hover
  }

  Rectangle {
    anchors.fill: parent
    radius: 6
    visible: root.active || (hover.hovered && root.interactive)
    color: root.active
      ? (root.isDark ? Qt.rgba(1, 1, 1, 0.14) : Qt.rgba(0, 0, 0, 0.10))
      : (root.isDark ? Qt.rgba(1, 1, 1, 0.09) : Qt.rgba(0, 0, 0, 0.06))
    border.width: root.active ? 1 : 0
    border.color: Util.alpha(Commons.Color.accent, 0.22)
  }

  // ------------------------------------------------------------ horizontal
  Row {
    id: contentRow
    visible: !root.vertical
    anchors.centerIn: parent
    spacing: Style.space(4)

    Text {
      visible: root.showStyleLabel
      anchors.verticalCenter: parent.verticalCenter
      textFormat: Text.PlainText
      text: Model.moduleDef(root.moduleId).short
      color: root.mutedColor
      font.family: root.fontFamily
      font.pixelSize: Style.font.caption
      renderType: Text.NativeRendering
    }

    Column {
      id: miniBlock
      visible: root.showMiniBlock
      anchors.verticalCenter: parent.verticalCenter
      spacing: Style.space(1)

      Text {
        visible: root.showLabel
        anchors.horizontalCenter: parent.horizontalCenter
        textFormat: Text.PlainText
        text: Model.moduleDef(root.moduleId).short
        color: root.mutedColor
        font.family: root.fontFamily
        font.pixelSize: Style.font.caption
        renderType: Text.NativeRendering
      }

      Text {
        width: root.minValueWidth
        horizontalAlignment: Text.AlignHCenter
        textFormat: Text.PlainText
        text: root.readoutText
        color: root.valueColor
        font.family: root.monoFamily
        font.pixelSize: root.barSize < Style.space(28) ? Style.font.bodySmall : Style.font.body
        renderType: Text.NativeRendering
      }
    }

    Loader {
      id: chartLoader
      visible: root.showChart
      active: root.showChart
      anchors.verticalCenter: parent.verticalCenter
      width: root.activeChartWidth
      height: root.chartHeight
      sourceComponent: {
        if (root.style === "BarChart") return barChartComponent
        if (root.isDualModule) return dualChartComponent
        return lineChartComponent
      }
    }

    Column {
      id: ioBlock
      visible: root.showIoTwoRow
      anchors.verticalCenter: parent.verticalCenter
      spacing: Style.space(1)

      Row {
        spacing: Style.space(2)
        anchors.right: parent.right

        Text {
          width: root.moduleId === "network" ? Style.space(10) : Style.space(9)
          horizontalAlignment: Text.AlignHCenter
          anchors.verticalCenter: parent.verticalCenter
          textFormat: Text.PlainText
          text: root.moduleId === "network" ? "↓" : "R"
          color: root.moduleId === "network" ? root.ioTopColor : root.mutedColor
          font.family: root.monoFamily
          font.pixelSize: Style.font.caption
          renderType: Text.NativeRendering
        }

        Text {
          width: root.ioValueWidth
          horizontalAlignment: Text.AlignRight
          anchors.verticalCenter: parent.verticalCenter
          textFormat: Text.PlainText
          text: root.ioTopText
          color: root.ioTopColor
          font.family: root.monoFamily
          font.pixelSize: root.barSize < Style.space(28) ? Style.font.caption : Style.font.bodySmall
          renderType: Text.NativeRendering
        }
      }

      Row {
        spacing: Style.space(2)
        anchors.right: parent.right

        Text {
          width: root.moduleId === "network" ? Style.space(10) : Style.space(9)
          horizontalAlignment: Text.AlignHCenter
          anchors.verticalCenter: parent.verticalCenter
          textFormat: Text.PlainText
          text: root.moduleId === "network" ? "↑" : "W"
          color: root.moduleId === "network" ? root.ioBottomColor : root.mutedColor
          font.family: root.monoFamily
          font.pixelSize: Style.font.caption
          renderType: Text.NativeRendering
        }

        Text {
          width: root.ioValueWidth
          horizontalAlignment: Text.AlignRight
          anchors.verticalCenter: parent.verticalCenter
          textFormat: Text.PlainText
          text: root.ioBottomText
          color: root.ioBottomColor
          font.family: root.monoFamily
          font.pixelSize: root.barSize < Style.space(28) ? Style.font.caption : Style.font.bodySmall
          renderType: Text.NativeRendering
        }
      }
    }
  }

  // -------------------------------------------------------------- vertical
  Column {
    id: vbox
    visible: root.vertical
    anchors.centerIn: parent
    width: root.cellWidth
    spacing: Style.space(1)

    Text {
      visible: root.showLabel
      width: parent.width
      horizontalAlignment: Text.AlignHCenter
      textFormat: Text.PlainText
      text: Model.moduleDef(root.moduleId).short
      color: root.mutedColor
      font.family: root.fontFamily
      font.pixelSize: Math.max(6, Style.font.caption - 2)
      fontSizeMode: Text.HorizontalFit
      minimumPixelSize: 5
      renderType: Text.NativeRendering
    }

    // IoTwoRow in a narrow vertical dock: two fit-to-width rate rows.
    Column {
      visible: root.showIoTwoRow
      width: parent.width
      spacing: 0

      Text {
        width: parent.width
        horizontalAlignment: Text.AlignHCenter
        textFormat: Text.PlainText
        text: root.ioTopText
        color: root.ioTopColor
        font.family: root.monoFamily
        font.pixelSize: Style.font.bodySmall
        fontSizeMode: Text.HorizontalFit
        minimumPixelSize: 5
        renderType: Text.NativeRendering
      }

      Text {
        width: parent.width
        horizontalAlignment: Text.AlignHCenter
        textFormat: Text.PlainText
        text: root.ioBottomText
        color: root.ioBottomColor
        font.family: root.monoFamily
        font.pixelSize: Style.font.bodySmall
        fontSizeMode: Text.HorizontalFit
        minimumPixelSize: 5
        renderType: Text.NativeRendering
      }
    }

    Text {
      visible: !root.showIoTwoRow
      width: parent.width
      horizontalAlignment: Text.AlignHCenter
      textFormat: Text.PlainText
      text: root.readoutText
      color: root.valueColor
      font.family: root.monoFamily
      font.pixelSize: Style.font.body
      fontSizeMode: Text.HorizontalFit
      minimumPixelSize: 5
      renderType: Text.NativeRendering
    }
  }

  // ------------------------------------------------------ chart components
  Component {
    id: lineChartComponent
    Charts.LineChart {
      width: root.activeChartWidth
      height: root.chartHeight
      series: root.primarySeries
      secondary: root.secondarySeries
      color: root.seriesColor
      secondaryColor: root.secondaryColor
      maxValue: 100
      fill: true
      fillOpacity: 0.22
      borderColor: root.subtleColor
    }
  }

  Component {
    id: dualChartComponent
    Charts.DualRateChart {
      width: root.activeChartWidth
      height: root.chartHeight
      topValues: root.dualTop
      bottomValues: root.dualBottom
      topColor: root.dualTopColor
      bottomColor: root.dualBottomColor
      borderColor: root.subtleColor
    }
  }

  Component {
    id: barChartComponent
    Charts.BarChart {
      width: root.activeChartWidth
      height: root.chartHeight
      bars: root.barChartBars
      fillColor: root.seriesColor
      trackColor: root.trackColor
      borderColor: root.subtleColor
    }
  }
}
