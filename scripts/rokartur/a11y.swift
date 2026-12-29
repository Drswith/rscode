// Adapted from rokartur/rscode port/tools/ui/ax-text.swift. Read only this fixture's AX windows.
import ApplicationServices
import Foundation

func attr(_ node: AXUIElement, _ name: String) -> AnyObject? {
    var result: AnyObject?
    return AXUIElementCopyAttributeValue(node, name as CFString, &result) == .success ? result : nil
}

func textArea(_ node: AXUIElement, _ prefix: String, _ depth: Int = 0) -> AXUIElement? {
    if attr(node, kAXRoleAttribute) as? String == kAXTextAreaRole {
        let labels = [kAXDescriptionAttribute, kAXTitleAttribute].compactMap { attr(node, $0) as? String }
        if prefix.isEmpty || labels.contains(where: { $0.hasPrefix(prefix) }) { return node }
    }
    guard depth < 30, let children = attr(node, kAXChildrenAttribute) as? [AXUIElement] else { return nil }
    for child in children {
        if let match = textArea(child, prefix, depth + 1) { return match }
    }
    return nil
}

guard AXIsProcessTrusted(), CommandLine.arguments.count == 3,
      let pid = pid_t(CommandLine.arguments[1]), pid > 1 else { exit(2) }
let app = AXUIElementCreateApplication(pid)
AXUIElementSetMessagingTimeout(app, 1)
guard let windows = attr(app, kAXWindowsAttribute) as? [AXUIElement], !windows.isEmpty else { exit(3) }
var result: [String: Any] = ["error": "no AXTextArea"]
let prefix = CommandLine.arguments[2]
func findArea() -> AXUIElement? {
    if let focused = attr(app, kAXFocusedUIElementAttribute),
       CFGetTypeID(focused) == AXUIElementGetTypeID(),
       let area = textArea(focused as! AXUIElement, prefix) { return area }
    for window in windows {
        if let area = textArea(window, prefix) { return area }
    }
    return nil
}
for attempt in 0..<3 {
    if let area = findArea() {
        result = ["value": attr(area, kAXValueAttribute) ?? NSNull(),
                  "line": attr(area, kAXInsertionPointLineNumberAttribute) ?? NSNull()]
        break
    }
    if attempt < 2 { Thread.sleep(forTimeInterval: 0.25) }
}
print(String(decoding: try JSONSerialization.data(withJSONObject: result), as: UTF8.self))
