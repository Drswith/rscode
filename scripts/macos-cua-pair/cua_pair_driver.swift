// macOS deterministic dual-window CoreGraphics driver for `cargo xtask cua-pair` (`ADR-0011`).
//
// Strictly forbidden: `open`, `osascript ... activate`, `BrowserWindow.focus()`.
// Uses:
//   - `CGWindowListCopyWindowInfo` for occlusion-independent window discovery
//   - `AXUIElement` only for exact position/size adjustment and traffic-light inset measurement
//     (never as a pixel or UI correctness oracle)
//   - `CGEvent` for deterministic physical mouse, scroll, drag, and keyboard input
//   - `/usr/sbin/screencapture -x -o -l <CGWindowID> <OUT>` for occlusion-free single-window PNGs
//     (with dynamic `CGWindowListCreateImage` dlsym fallback if needed)

import AppKit
import ApplicationServices
import CoreGraphics
import Foundation

// MARK: - Helpers

private func emitJSON(_ obj: [String: Any]) {
    guard let data = try? JSONSerialization.data(withJSONObject: obj, options: []),
          let line = String(data: data, encoding: .utf8) else {
        FileHandle.standardOutput.write(Data("{\"ok\":false,\"error\":\"json_encode_failed\"}\n".utf8))
        return
    }
    FileHandle.standardOutput.write(Data((line + "\n").utf8))
    fflush(stdout)
}

private func emitError(_ msg: String) {
    emitJSON(["ok": false, "error": msg])
}

private func primaryBackingScale() -> Double {
    if Thread.isMainThread, let scale = NSScreen.main?.backingScaleFactor {
        return Double(scale)
    }
    var scale: Double = 1.0
    if let mainDisplay = CGMainDisplayID() as CGDirectDisplayID?,
       let mode = CGDisplayCopyDisplayMode(mainDisplay) {
        let pxW = mode.pixelWidth
        let ptW = mode.width
        if ptW > 0 {
            scale = Double(pxW) / Double(ptW)
        }
    }
    return scale > 0 ? scale : 1.0
}

private func screenBounds() -> (Double, Double) {
    let rect = CGDisplayBounds(CGMainDisplayID())
    return (Double(rect.width), Double(rect.height))
}

private func windowInfoForPid(_ pid: Int32, minW: Double, minH: Double) -> [String: Any]? {
    let options: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
    guard let raw = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[String: Any]] else {
        return nil
    }
    return pickBestWindow(raw, pid: pid, minW: minW, minH: minH)
        ?? {
            let allRaw = CGWindowListCopyWindowInfo([.optionAll, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
            return pickBestWindow(allRaw, pid: pid, minW: minW, minH: minH)
        }()
}

private func pickBestWindow(_ raw: [[String: Any]], pid: Int32, minW: Double, minH: Double) -> [String: Any]? {
    var best: [String: Any]?
    var bestArea: Double = -1
    for entry in raw {
        guard let ownerPid = entry[kCGWindowOwnerPID as String] as? NSNumber,
              ownerPid.int32Value == pid else { continue }
        let layer = (entry[kCGWindowLayer as String] as? NSNumber)?.intValue ?? -1
        guard layer == 0 else { continue }
        guard let boundsDict = entry[kCGWindowBounds as String] as? [String: Any],
              let x = (boundsDict["X"] as? NSNumber)?.doubleValue,
              let y = (boundsDict["Y"] as? NSNumber)?.doubleValue,
              let w = (boundsDict["Width"] as? NSNumber)?.doubleValue,
              let h = (boundsDict["Height"] as? NSNumber)?.doubleValue else { continue }
        guard w >= minW && h >= minH else { continue }
        let area = w * h
        if area > bestArea {
            bestArea = area
            let winId = (entry[kCGWindowNumber as String] as? NSNumber)?.uint32Value ?? 0
            let title = (entry[kCGWindowName as String] as? String) ?? ""
            let ownerName = (entry[kCGWindowOwnerName as String] as? String) ?? ""
            best = [
                "window_id": winId,
                "pid": pid,
                "owner_name": ownerName,
                "title": title,
                "x": x,
                "y": y,
                "width": w,
                "height": h,
                "backing_scale": primaryBackingScale(),
            ]
        }
    }
    return best
}

private func axGetPoint(_ elem: AXUIElement, _ attr: String) -> CGPoint? {
    var raw: CFTypeRef?
    guard AXUIElementCopyAttributeValue(elem, attr as CFString, &raw) == .success,
          let val = raw,
          CFGetTypeID(val) == AXValueGetTypeID() else { return nil }
    var pt = CGPoint.zero
    return AXValueGetValue(val as! AXValue, .cgPoint, &pt) ? pt : nil
}

private func axGetSize(_ elem: AXUIElement, _ attr: String) -> CGSize? {
    var raw: CFTypeRef?
    guard AXUIElementCopyAttributeValue(elem, attr as CFString, &raw) == .success,
          let val = raw,
          CFGetTypeID(val) == AXValueGetTypeID() else { return nil }
    var sz = CGSize.zero
    return AXValueGetValue(val as! AXValue, .cgSize, &sz) ? sz : nil
}

private func findBestAXWindow(_ pid: Int32) -> AXUIElement? {
    guard AXIsProcessTrusted() else { return nil }
    let app = AXUIElementCreateApplication(pid)
    var raw: CFTypeRef?
    guard AXUIElementCopyAttributeValue(app, kAXWindowsAttribute as CFString, &raw) == .success,
          let windows = raw as? [AXUIElement] else { return nil }
    var best: AXUIElement?
    var bestArea: Double = -1
    for w in windows {
        let sz = axGetSize(w, kAXSizeAttribute) ?? .zero
        let area = Double(sz.width * sz.height)
        if area > bestArea {
            bestArea = area
            best = w
        }
    }
    return best
}

private func measureTrafficLightInset(_ pid: Int32, winX: Double, winY: Double) -> [String: Any]? {
    guard let win = findBestAXWindow(pid) else { return nil }
    let attrs = [kAXCloseButtonAttribute, kAXMinimizeButtonAttribute, kAXZoomButtonAttribute]
    var maxRight: Double = 0
    var minTop: Double = Double.greatestFiniteMagnitude
    var maxBottom: Double = 0
    var found = 0
    for attr in attrs {
        var raw: CFTypeRef?
        guard AXUIElementCopyAttributeValue(win, attr as CFString, &raw) == .success,
              let btn = raw else { continue }
        let axBtn = btn as! AXUIElement
        if let pt = axGetPoint(axBtn, kAXPositionAttribute),
           let sz = axGetSize(axBtn, kAXSizeAttribute) {
            let relLeft = Double(pt.x) - winX
            let relTop = Double(pt.y) - winY
            let relRight = relLeft + Double(sz.width)
            let relBottom = relTop + Double(sz.height)
            if relRight > maxRight { maxRight = relRight }
            if relTop < minTop { minTop = relTop }
            if relBottom > maxBottom { maxBottom = relBottom }
            found += 1
        }
    }
    guard found > 0 else { return nil }
    return [
        "left": maxRight,
        "top": minTop,
        "bottom": maxBottom,
        "buttons_found": found,
    ]
}

private func setWindowBounds(pid: Int32, x: Double, y: Double, width: Double, height: Double) -> [String: Any] {
    var axMoved = false
    var axResized = false
    if let win = findBestAXWindow(pid) {
        var pt = CGPoint(x: x, y: y)
        if let posVal = AXValueCreate(.cgPoint, &pt) {
            axMoved = (AXUIElementSetAttributeValue(win, kAXPositionAttribute as CFString, posVal) == .success)
        }
        var sz = CGSize(width: width, height: height)
        if let szVal = AXValueCreate(.cgSize, &sz) {
            axResized = (AXUIElementSetAttributeValue(win, kAXSizeAttribute as CFString, szVal) == .success)
        }
        // Re-apply position after resize in case the window manager constrained size first.
        if let posVal = AXValueCreate(.cgPoint, &pt) {
            _ = AXUIElementSetAttributeValue(win, kAXPositionAttribute as CFString, posVal)
        }
    }
    usleep(120_000)
    guard var info = windowInfoForPid(pid, minW: 200, minH: 150) else {
        return ["ok": false, "error": "window_not_found_after_resize", "ax_moved": axMoved, "ax_resized": axResized]
    }
    let wx = (info["x"] as? Double) ?? x
    let wy = (info["y"] as? Double) ?? y
    if let inset = measureTrafficLightInset(pid, winX: wx, winY: wy) {
        info["traffic_light_inset"] = inset
    }
    info["ax_moved"] = axMoved
    info["ax_resized"] = axResized
    info["ok"] = true
    return info
}

private func readPngPixelDims(_ path: String) -> (Int, Int)? {
    guard let handle = FileHandle(forReadingAtPath: path) else { return nil }
    defer { try? handle.close() }
    let header = handle.readData(ofLength: 24)
    guard header.count >= 24 else { return nil }
    let sig: [UInt8] = [137, 80, 78, 71, 13, 10, 26, 10]
    let bytes = [UInt8](header)
    guard Array(bytes[0..<8]) == sig else { return nil }
    let w = (Int(bytes[16]) << 24) | (Int(bytes[17]) << 16) | (Int(bytes[18]) << 8) | Int(bytes[19])
    let h = (Int(bytes[20]) << 24) | (Int(bytes[21]) << 16) | (Int(bytes[22]) << 8) | Int(bytes[23])
    return (w, h)
}

private func fallbackCGWindowCapture(windowID: CGWindowID, outPath: String) -> Bool {
    typealias CreateImageFn = @convention(c) (CGRect, UInt32, UInt32, UInt32) -> Unmanaged<CGImage>?
    let rtldDefault = UnsafeMutableRawPointer(bitPattern: -2)
    guard let sym = dlsym(rtldDefault, "CGWindowListCreateImage") else { return false }
    let createFn = unsafeBitCast(sym, to: CreateImageFn.self)
    let optIncludingWindow: UInt32 = 1 << 3 // kCGWindowListOptionIncludingWindow
    let boundsIgnoreFraming: UInt32 = 1 << 0 // kCGWindowImageBoundsIgnoreFraming
    guard let cgImg = createFn(.null, optIncludingWindow, windowID, boundsIgnoreFraming)?.takeRetainedValue() else {
        return false
    }
    let rep = NSBitmapImageRep(cgImage: cgImg)
    guard let png = rep.representation(using: .png, properties: [:]) else { return false }
    do {
        try png.write(to: URL(fileURLWithPath: outPath))
        return true
    } catch {
        return false
    }
}

private func captureWindow(windowID: CGWindowID, outPath: String, pid: Int32?) -> [String: Any] {
    let parent = (outPath as NSString).deletingLastPathComponent
    if !parent.isEmpty {
        try? FileManager.default.createDirectory(atPath: parent, withIntermediateDirectories: true)
    }
    let proc = Process()
    proc.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
    // -x: silent, -o: omit window shadow so bounds match exact logical window rect
    proc.arguments = ["-x", "-o", "-l", String(windowID), outPath]
    let errPipe = Pipe()
    proc.standardError = errPipe
    var method = "screencapture"
    var ok = false
    do {
        try proc.run()
        proc.waitUntilExit()
        ok = (proc.terminationStatus == 0 && FileManager.default.fileExists(atPath: outPath))
    } catch {
        ok = false
    }
    if !ok {
        if fallbackCGWindowCapture(windowID: windowID, outPath: outPath) {
            ok = true
            method = "cgwindow_list_create_image"
        } else {
            let stderrText = String(data: errPipe.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8) ?? ""
            var msg = "capture_failed"
            if !CGPreflightScreenCaptureAccess() {
                msg = "screen_recording_permission_denied"
            }
            return [
                "ok": false,
                "error": msg,
                "status": proc.terminationStatus,
                "screen_capture_access": CGPreflightScreenCaptureAccess(),
                "stderr": stderrText,
            ]
        }
    }
    guard let (pw, ph) = readPngPixelDims(outPath) else {
        return ["ok": false, "error": "invalid_png_output", "path": outPath]
    }
    var lw = Double(pw) / primaryBackingScale()
    var lh = Double(ph) / primaryBackingScale()
    var trafficInset: [String: Any]?
    if let p = pid, let info = windowInfoForPid(p, minW: 200, minH: 150) {
        lw = (info["width"] as? Double) ?? lw
        lh = (info["height"] as? Double) ?? lh
        trafficInset = measureTrafficLightInset(p, winX: (info["x"] as? Double) ?? 0, winY: (info["y"] as? Double) ?? 0)
    }
    let scale = lw > 0 ? (Double(pw) / lw) : primaryBackingScale()
    var resp: [String: Any] = [
        "ok": true,
        "method": method,
        "path": outPath,
        "window_id": windowID,
        "pixel_width": pw,
        "pixel_height": ph,
        "logical_width": lw,
        "logical_height": lh,
        "backing_scale": scale,
    ]
    if let inset = trafficInset {
        resp["traffic_light_inset"] = inset
    }
    return resp
}

// MARK: - CGEvent Input Delivery

private func postEvent(_ ev: CGEvent, pid: Int32?, mode: String) {
    if mode == "pid", let targetPid = pid {
        ev.postToPid(targetPid)
    } else {
        ev.post(tap: .cghidEventTap)
    }
}

private func mouseMove(x: Double, y: Double, pid: Int32?, mode: String) {
    if let ev = CGEvent(mouseEventSource: nil, mouseType: .mouseMoved, mouseCursorPosition: CGPoint(x: x, y: y), mouseButton: .left) {
        postEvent(ev, pid: pid, mode: mode)
    }
}

private func mouseButtonEvent(type: CGEventType, button: CGMouseButton, x: Double, y: Double, clickState: Int64, pid: Int32?, mode: String) {
    if let ev = CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: CGPoint(x: x, y: y), mouseButton: button) {
        ev.setIntegerValueField(.mouseEventClickState, value: clickState)
        postEvent(ev, pid: pid, mode: mode)
    }
}

private func keyCodeForName(_ raw: String) -> CGKeyCode? {
    let k = raw.lowercased()
    switch k {
    case "a": return 0
    case "s": return 1
    case "d": return 2
    case "f": return 3
    case "h": return 4
    case "g": return 5
    case "z": return 6
    case "x": return 7
    case "c": return 8
    case "v": return 9
    case "b": return 11
    case "q": return 12
    case "w": return 13
    case "e": return 14
    case "r": return 15
    case "y": return 16
    case "t": return 17
    case "1": return 18
    case "2": return 19
    case "3": return 20
    case "4": return 21
    case "6": return 22
    case "5": return 23
    case "=": return 24
    case "9": return 25
    case "7": return 26
    case "-": return 27
    case "8": return 28
    case "0": return 29
    case "]": return 30
    case "o": return 31
    case "u": return 32
    case "[": return 33
    case "i": return 34
    case "p": return 35
    case "return", "enter": return 36
    case "l": return 37
    case "j": return 38
    case "'": return 39
    case "k": return 40
    case ";": return 41
    case "\\": return 42
    case ",": return 43
    case "/": return 44
    case "n": return 45
    case "m": return 46
    case ".": return 47
    case "tab": return 48
    case "space", " ": return 49
    case "`", "grave", "backquote": return 50
    case "backspace", "delete": return 51
    case "escape", "esc": return 53
    case "f1": return 122
    case "f2": return 120
    case "f5": return 96
    case "f12": return 111
    case "left", "arrowleft": return 123
    case "right", "arrowright": return 124
    case "down", "arrowdown": return 125
    case "up", "arrowup": return 126
    case "home": return 115
    case "end": return 119
    case "pageup": return 116
    case "pagedown": return 121
    case "forwarddelete": return 117
    default: return nil
    }
}

private func flagsForMods(_ mods: [String]) -> CGEventFlags {
    var flags: CGEventFlags = []
    for m in mods {
        switch m.lowercased() {
        case "cmd", "command", "meta", "super": flags.insert(.maskCommand)
        case "shift": flags.insert(.maskShift)
        case "alt", "option": flags.insert(.maskAlternate)
        case "ctrl", "control": flags.insert(.maskControl)
        default: break
        }
    }
    return flags
}

private func sendKey(keyName: String, mods: [String], pid: Int32?, mode: String) -> Bool {
    guard let code = keyCodeForName(keyName) else { return false }
    let flags = flagsForMods(mods)
    guard let down = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: true),
          let up = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: false) else {
        return false
    }
    down.flags = flags
    up.flags = flags
    postEvent(down, pid: pid, mode: mode)
    usleep(18_000)
    postEvent(up, pid: pid, mode: mode)
    return true
}

private func sendUnicodeText(_ text: String, pid: Int32?, mode: String) {
    let utf16 = Array(text.utf16)
    var idx = 0
    while idx < utf16.count {
        let end = min(idx + 1, utf16.count)
        var slice = Array(utf16[idx..<end])
        if let down = CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: true),
           let up = CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: false) {
            down.keyboardSetUnicodeString(stringLength: slice.count, unicodeString: &slice)
            up.keyboardSetUnicodeString(stringLength: slice.count, unicodeString: &slice)
            postEvent(down, pid: pid, mode: mode)
            usleep(8_000)
            postEvent(up, pid: pid, mode: mode)
            usleep(10_000)
        }
        idx = end
    }
}

// MARK: - Command Dispatch

private func handleCommand(_ req: [String: Any]) -> Bool {
    guard let cmd = req["cmd"] as? String else {
        emitError("missing cmd")
        return true
    }
    let pid = (req["pid"] as? NSNumber)?.int32Value
    let postMode = (req["post"] as? String) ?? "hid"

    switch cmd {
    case "ping":
        let (sw, sh) = screenBounds()
        emitJSON([
            "ok": true,
            "backing_scale": primaryBackingScale(),
            "screen_width": sw,
            "screen_height": sh,
            "ax_trusted": AXIsProcessTrusted(),
            "screen_capture_access": CGPreflightScreenCaptureAccess(),
        ])
    case "find_window":
        guard let targetPid = pid else { emitError("missing pid"); return true }
        let minW = (req["min_width"] as? NSNumber)?.doubleValue ?? 400
        let minH = (req["min_height"] as? NSNumber)?.doubleValue ?? 300
        guard var info = windowInfoForPid(targetPid, minW: minW, minH: minH) else {
            emitError("window_not_found")
            return true
        }
        let wx = (info["x"] as? Double) ?? 0
        let wy = (info["y"] as? Double) ?? 0
        if let inset = measureTrafficLightInset(targetPid, winX: wx, winY: wy) {
            info["traffic_light_inset"] = inset
        }
        info["ok"] = true
        emitJSON(info)
    case "set_window_bounds":
        guard let targetPid = pid,
              let x = (req["x"] as? NSNumber)?.doubleValue,
              let y = (req["y"] as? NSNumber)?.doubleValue,
              let w = (req["width"] as? NSNumber)?.doubleValue,
              let h = (req["height"] as? NSNumber)?.doubleValue else {
            emitError("set_window_bounds requires pid,x,y,width,height")
            return true
        }
        emitJSON(setWindowBounds(pid: targetPid, x: x, y: y, width: w, height: h))
    case "capture":
        guard let winId = (req["window_id"] as? NSNumber)?.uint32Value,
              let out = req["out"] as? String else {
            emitError("capture requires window_id,out")
            return true
        }
        emitJSON(captureWindow(windowID: winId, outPath: out, pid: pid))
    case "move", "park_cursor":
        guard let x = (req["x"] as? NSNumber)?.doubleValue,
              let y = (req["y"] as? NSNumber)?.doubleValue else {
            emitError("move requires x,y")
            return true
        }
        mouseMove(x: x, y: y, pid: pid, mode: postMode)
        emitJSON(["ok": true, "x": x, "y": y])
    case "click":
        guard let x = (req["x"] as? NSNumber)?.doubleValue,
              let y = (req["y"] as? NSNumber)?.doubleValue else {
            emitError("click requires x,y")
            return true
        }
        let btnStr = (req["button"] as? String) ?? "left"
        let count = (req["count"] as? NSNumber)?.int64Value ?? 1
        let isRight = (btnStr == "right")
        let button: CGMouseButton = isRight ? .right : .left
        let downType: CGEventType = isRight ? .rightMouseDown : .leftMouseDown
        let upType: CGEventType = isRight ? .rightMouseUp : .leftMouseUp
        mouseMove(x: x, y: y, pid: pid, mode: postMode)
        usleep(20_000)
        for c in 1...max(1, count) {
            mouseButtonEvent(type: downType, button: button, x: x, y: y, clickState: c, pid: pid, mode: postMode)
            usleep(25_000)
            mouseButtonEvent(type: upType, button: button, x: x, y: y, clickState: c, pid: pid, mode: postMode)
            if c < count { usleep(40_000) }
        }
        emitJSON(["ok": true])
    case "mouse_down":
        guard let x = (req["x"] as? NSNumber)?.doubleValue,
              let y = (req["y"] as? NSNumber)?.doubleValue else {
            emitError("mouse_down requires x,y")
            return true
        }
        let isRight = ((req["button"] as? String) == "right")
        mouseButtonEvent(
            type: isRight ? .rightMouseDown : .leftMouseDown,
            button: isRight ? .right : .left,
            x: x, y: y, clickState: 1, pid: pid, mode: postMode
        )
        emitJSON(["ok": true])
    case "mouse_up":
        guard let x = (req["x"] as? NSNumber)?.doubleValue,
              let y = (req["y"] as? NSNumber)?.doubleValue else {
            emitError("mouse_up requires x,y")
            return true
        }
        let isRight = ((req["button"] as? String) == "right")
        mouseButtonEvent(
            type: isRight ? .rightMouseUp : .leftMouseUp,
            button: isRight ? .right : .left,
            x: x, y: y, clickState: 1, pid: pid, mode: postMode
        )
        emitJSON(["ok": true])
    case "press_move_cancel":
        guard let downX = (req["down_x"] as? NSNumber)?.doubleValue,
              let downY = (req["down_y"] as? NSNumber)?.doubleValue,
              let outX = (req["out_x"] as? NSNumber)?.doubleValue,
              let outY = (req["out_y"] as? NSNumber)?.doubleValue else {
            emitError("press_move_cancel requires down_x,down_y,out_x,out_y")
            return true
        }
        mouseMove(x: downX, y: downY, pid: pid, mode: postMode)
        usleep(20_000)
        mouseButtonEvent(type: .leftMouseDown, button: .left, x: downX, y: downY, clickState: 1, pid: pid, mode: postMode)
        usleep(40_000)
        mouseMove(x: outX, y: outY, pid: pid, mode: postMode)
        usleep(40_000)
        mouseButtonEvent(type: .leftMouseUp, button: .left, x: outX, y: outY, clickState: 1, pid: pid, mode: postMode)
        emitJSON(["ok": true])
    case "drag":
        guard let fx = (req["from_x"] as? NSNumber)?.doubleValue,
              let fy = (req["from_y"] as? NSNumber)?.doubleValue,
              let tx = (req["to_x"] as? NSNumber)?.doubleValue,
              let ty = (req["to_y"] as? NSNumber)?.doubleValue else {
            emitError("drag requires from_x,from_y,to_x,to_y")
            return true
        }
        let steps = max(1, (req["steps"] as? NSNumber)?.intValue ?? 8)
        mouseMove(x: fx, y: fy, pid: pid, mode: postMode)
        usleep(20_000)
        mouseButtonEvent(type: .leftMouseDown, button: .left, x: fx, y: fy, clickState: 1, pid: pid, mode: postMode)
        for i in 1...steps {
            let t = Double(i) / Double(steps)
            let px = fx + (tx - fx) * t
            let py = fy + (ty - fy) * t
            if let ev = CGEvent(mouseEventSource: nil, mouseType: .leftMouseDragged, mouseCursorPosition: CGPoint(x: px, y: py), mouseButton: .left) {
                postEvent(ev, pid: pid, mode: postMode)
            }
            usleep(16_000)
        }
        mouseButtonEvent(type: .leftMouseUp, button: .left, x: tx, y: ty, clickState: 1, pid: pid, mode: postMode)
        emitJSON(["ok": true])
    case "scroll":
        guard let x = (req["x"] as? NSNumber)?.doubleValue,
              let y = (req["y"] as? NSNumber)?.doubleValue else {
            emitError("scroll requires x,y")
            return true
        }
        let dx = Int32((req["dx"] as? NSNumber)?.intValue ?? 0)
        let dy = Int32((req["dy"] as? NSNumber)?.intValue ?? 0)
        mouseMove(x: x, y: y, pid: pid, mode: postMode)
        usleep(15_000)
        if let ev = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 2, wheel1: dy, wheel2: dx, wheel3: 0) {
            postEvent(ev, pid: pid, mode: postMode)
        }
        emitJSON(["ok": true])
    case "key":
        guard let keyName = req["key"] as? String else { emitError("key requires key"); return true }
        let mods = (req["mods"] as? [String]) ?? []
        if sendKey(keyName: keyName, mods: mods, pid: pid, mode: postMode) {
            emitJSON(["ok": true])
        } else {
            emitError("unknown_key:\(keyName)")
        }
    case "type_text":
        guard let text = req["text"] as? String else { emitError("type_text requires text"); return true }
        sendUnicodeText(text, pid: pid, mode: postMode)
        emitJSON(["ok": true])
    case "wait_ms":
        let ms = max(0, (req["ms"] as? NSNumber)?.intValue ?? 0)
        if ms > 0 { usleep(UInt32(ms) * 1000) }
        emitJSON(["ok": true])
    case "quit":
        emitJSON(["ok": true])
        return false
    default:
        emitError("unknown_cmd:\(cmd)")
    }
    return true
}

// MARK: - Main Entry

if CommandLine.arguments.contains("--self-test") {
    let (sw, sh) = screenBounds()
    emitJSON([
        "ok": true,
        "self_test": true,
        "backing_scale": primaryBackingScale(),
        "screen_width": sw,
        "screen_height": sh,
        "ax_trusted": AXIsProcessTrusted(),
        "screen_capture_access": CGPreflightScreenCaptureAccess(),
        "screencapture_exists": FileManager.default.isExecutableFile(atPath: "/usr/sbin/screencapture"),
        "sample_window_count": (CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]])?.count ?? 0,
    ])
    exit(0)
}

while let line = readLine(strippingNewline: true) {
    let trimmed = line.trimmingCharacters(in: .whitespacesAndNewlines)
    if trimmed.isEmpty { continue }
    guard let data = trimmed.data(using: .utf8),
          let obj = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] else {
        emitError("invalid_json")
        continue
    }
    if !handleCommand(obj) {
        break
    }
}
