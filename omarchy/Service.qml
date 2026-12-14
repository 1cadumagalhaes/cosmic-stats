pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io

// Single long-lived cosmic-stats-sampler process shared by the bar widget and
// its popup. Ticks, histories and formatting all live in the Rust helper; QML
// only forwards settings/commands and stores the latest snapshot.
Singleton {
  id: root

  property var snapshot: ({})
  property bool ready: false
  property bool missing: false
  property string samplerError: ""
  property int restartCount: 0
  property bool destroying: false

  // Active popup view sent to the sampler ("cpu", ..., "settings", or "").
  property string popupView: ""
  // Last `set` payload requested by the bar widget.
  property var setPayload: null
  property string sentSetJson: ""

  // Plugin directory (the folder holding this file), with a trailing slash.
  readonly property string pluginDir: {
    var url = String(Qt.resolvedUrl("."))
    if (url.indexOf("file://") === 0) url = url.substring(7)
    if (url.charAt(url.length - 1) !== "/") url += "/"
    return url
  }

  function send(command) {
    if (!sampler.running) return
    try {
      sampler.write(JSON.stringify(command) + "\n")
    } catch (error) {
      // Process vanished between the running check and the write; onExited
      // handles recovery.
    }
  }

  function setSettings(payload) {
    if (!payload) return
    root.setPayload = payload
    var text = JSON.stringify(payload)
    if (text === root.sentSetJson) return
    root.sentSetJson = text
    var command = { cmd: "set" }
    for (var key in payload) command[key] = payload[key]
    send(command)
  }

  function setPopupView(view) {
    var next = view === undefined || view === null ? "" : String(view)
    if (next === root.popupView) return
    root.popupView = next
    send({ cmd: "popup", view: next === "" ? null : next })
  }

  function resetNetwork() {
    send({ cmd: "reset-network" })
  }

  function refresh() {
    send({ cmd: "refresh" })
  }

  function ingest(line) {
    var text = String(line || "").trim()
    if (!text || text.length > 1048576) return
    var data
    try {
      data = JSON.parse(text)
    } catch (error) {
      return
    }
    if (!data || typeof data !== "object") return
    root.snapshot = data
    root.ready = true
    root.missing = false
    root.samplerError = ""
    root.restartCount = 0
  }

  Process {
    id: sampler
    // Resolution order from CONTRACT.md: plugin-relative omarchy/bin/, then
    // ~/.local/bin/, then PATH.
    command: [
      "/bin/sh", "-c",
      'for p in "$1/bin/cosmic-stats-sampler" "$HOME/.local/bin/cosmic-stats-sampler"; do if [ -x "$p" ]; then exec "$p"; fi; done; exec cosmic-stats-sampler',
      "sh", root.pluginDir
    ]
    stdinEnabled: true
    running: true

    stdout: SplitParser {
      onRead: function(line) { root.ingest(line) }
    }

    onStarted: {
      root.sentSetJson = ""
      if (root.setPayload) root.setSettings(root.setPayload)
      if (root.popupView !== "") root.send({ cmd: "popup", view: root.popupView })
    }

    onExited: function(code, status) {
      root.ready = false
      root.missing = code === 127 || code === 126
      root.samplerError = code === 127 ? "sampler not found"
        : (code === 126 ? "sampler not executable" : "sampler exited (" + code + ")")
      if (root.destroying) return
      root.restartCount += 1
      // Exponential backoff capped at 30 s; a missing binary never tight-loops.
      restartTimer.interval = Math.min(30000, 1000 * Math.pow(2, Math.min(5, root.restartCount - 1)))
      restartTimer.restart()
    }
  }

  Timer {
    id: restartTimer
    repeat: false
    interval: 1000
    onTriggered: if (!root.destroying && !sampler.running) sampler.running = true
  }

  Component.onDestruction: {
    root.destroying = true
    restartTimer.stop()
    if (sampler.running) sampler.running = false
  }
}
