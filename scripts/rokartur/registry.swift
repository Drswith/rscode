// Inspect a private child process's NSMenu without opening or selecting any menu.
import ApplicationServices
import Foundation

func attribute(_ node: AXUIElement, _ name: String) -> AnyObject? {
    var value: AnyObject?
    guard AXUIElementCopyAttributeValue(node, name as CFString, &value) == .success else { return nil }
    return value
}

func children(_ node: AXUIElement) -> [AXUIElement] {
    attribute(node, kAXChildrenAttribute) as? [AXUIElement] ?? []
}

func menu(_ root: AXUIElement, isBar: Bool = false) -> [[String:Any]] {
    // The first item of an AXMenuBar belongs to macOS (Apple), not the application.
    children(root).dropFirst(isBar ? 1 : 0).map { item in
        let label = attribute(item, kAXTitleAttribute) as? String ?? ""
        let role = attribute(item, kAXRoleAttribute) as? String ?? ""
        var result: [String:Any] = ["label":label,"role":role]
        if let enabled = attribute(item,kAXEnabledAttribute) { result["enabled"] = enabled }
        result["checked"] = attribute(item,kAXMenuItemMarkCharAttribute) != nil
        for key in [kAXMenuItemCmdCharAttribute, kAXMenuItemCmdModifiersAttribute,
                    kAXMenuItemCmdGlyphAttribute, kAXMenuItemCmdVirtualKeyAttribute] {
            if let raw = attribute(item,key) { result[key] = raw }
        }
        if let sub = children(item).first(where: { attribute($0, kAXRoleAttribute) as? String == kAXMenuRole }) {
            result["type"] = "submenu"
            result["submenu"] = menu(sub)
        } else {
            result["type"] = label.isEmpty ? "separator" : "normal"
        }
        return result
    }
}

guard AXIsProcessTrusted(), CommandLine.arguments.count == 2,
      let pid = pid_t(CommandLine.arguments[1]), pid > 1 else { exit(2) }
let app = AXUIElementCreateApplication(pid)
AXUIElementSetMessagingTimeout(app, 1)
guard let bar = attribute(app,kAXMenuBarAttribute), CFGetTypeID(bar) == AXUIElementGetTypeID() else { exit(3) }
let entries = menu(bar as! AXUIElement, isBar: true)
guard !entries.isEmpty else { exit(4) }
var result: [String:Any] = ["items": entries]
if let frontmost = attribute(app, kAXFrontmostAttribute) { result["frontmost"] = frontmost }
print(String(decoding: try JSONSerialization.data(withJSONObject: result), as: UTF8.self))
