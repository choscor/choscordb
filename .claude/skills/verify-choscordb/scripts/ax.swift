import ApplicationServices
import AppKit
import Foundation

struct Failure: Error {
    let message: String
}

func attribute(_ element: AXUIElement, _ name: String) -> AnyObject? {
    var value: AnyObject?
    let status = AXUIElementCopyAttributeValue(element, name as CFString, &value)
    return status == .success ? value : nil
}

func text(_ element: AXUIElement, _ name: String) -> String {
    guard let value = attribute(element, name) else { return "" }
    if let string = value as? String { return string }
    if let number = value as? NSNumber { return number.stringValue }
    return ""
}

func children(_ element: AXUIElement) -> [AXUIElement] {
    (attribute(element, kAXChildrenAttribute) as? [AXUIElement]) ?? []
}

func frame(_ element: AXUIElement) -> [Int] {
    var origin = CGPoint.zero
    var size = CGSize.zero
    if let position = attribute(element, kAXPositionAttribute) {
        AXValueGetValue(position as! AXValue, .cgPoint, &origin)
    }
    if let extent = attribute(element, kAXSizeAttribute) {
        AXValueGetValue(extent as! AXValue, .cgSize, &size)
    }
    return [Int(origin.x), Int(origin.y), Int(size.width), Int(size.height)]
}

struct Node {
    let element: AXUIElement
    let path: String
    let depth: Int
}

func describe(_ node: Node) -> [String: Any] {
    let element = node.element
    var value = text(element, kAXValueAttribute)
    if value.count > 200 { value = String(value.prefix(200)) + "…" }
    return [
        "path": node.path,
        "role": text(element, kAXRoleAttribute),
        "subrole": text(element, kAXSubroleAttribute),
        "title": text(element, kAXTitleAttribute),
        "description": text(element, kAXDescriptionAttribute),
        "identifier": text(element, "AXIdentifier"),
        "value": value,
        "enabled": text(element, kAXEnabledAttribute),
        "focused": text(element, kAXFocusedAttribute),
        "frame": frame(element),
    ]
}

func walk(_ root: AXUIElement, rootPath: String, maxDepth: Int) -> [Node] {
    var result: [Node] = []
    var stack = [Node(element: root, path: rootPath, depth: 0)]
    while let node = stack.popLast() {
        result.append(node)
        if node.depth >= maxDepth { continue }
        let kids = children(node.element)
        for (index, child) in kids.enumerated().reversed() {
            let role = text(child, kAXRoleAttribute)
            stack.append(Node(element: child, path: "\(node.path)/\(index):\(role)", depth: node.depth + 1))
        }
    }
    return result
}

func application(_ pid: pid_t) throws -> AXUIElement {
    guard NSRunningApplication(processIdentifier: pid) != nil else {
        throw Failure(message: "no running application with pid \(pid)")
    }
    guard AXIsProcessTrusted() else {
        throw Failure(message: "this terminal is not trusted for Accessibility")
    }
    return AXUIElementCreateApplication(pid)
}

func windowRoots(_ app: AXUIElement) -> [Node] {
    let windows = (attribute(app, kAXWindowsAttribute) as? [AXUIElement]) ?? []
    return windows.enumerated().map { index, window in
        Node(element: window, path: "window[\(index)]", depth: 0)
    }
}

func everything(_ app: AXUIElement, includeMenus: Bool, maxDepth: Int) -> [Node] {
    var nodes: [Node] = []
    for root in windowRoots(app) {
        nodes += walk(root.element, rootPath: root.path, maxDepth: maxDepth)
    }
    if includeMenus, let bar = attribute(app, kAXMenuBarAttribute) {
        nodes += walk(bar as! AXUIElement, rootPath: "menubar", maxDepth: maxDepth)
    }
    return nodes
}

struct Query {
    var identifier: String?
    var name: String?
    var role: String?
    var index = 0
}

func matches(_ element: AXUIElement, _ query: Query) -> Bool {
    if let role = query.role, text(element, kAXRoleAttribute) != role { return false }
    if let identifier = query.identifier {
        let actual = text(element, "AXIdentifier")
        if actual != identifier && !actual.hasSuffix("." + identifier) { return false }
    }
    if let name = query.name {
        let labels = [kAXTitleAttribute, kAXDescriptionAttribute].map { text(element, $0) }
        if !labels.contains(name) { return false }
    }
    return query.identifier != nil || query.name != nil || query.role != nil
}

func locate(_ app: AXUIElement, _ query: Query) throws -> Node {
    let found = everything(app, includeMenus: false, maxDepth: 60).filter { matches($0.element, query) }
    guard query.index < found.count else {
        throw Failure(message: "no element matches \(query) (found \(found.count))")
    }
    return found[query.index]
}

func emit(_ object: Any) {
    let data = try! JSONSerialization.data(withJSONObject: object, options: [.sortedKeys])
    print(String(data: data, encoding: .utf8)!)
}

func check(_ status: AXError, _ what: String) throws {
    guard status == .success else { throw Failure(message: "\(what) failed with AXError \(status.rawValue)") }
}

func press(_ element: AXUIElement) throws {
    try check(AXUIElementPerformAction(element, kAXPressAction as CFString), "AXPress")
}

func menu(_ app: AXUIElement, _ titles: [String]) throws {
    guard let barObject = attribute(app, kAXMenuBarAttribute) else { throw Failure(message: "no menu bar") }
    var current = barObject as! AXUIElement
    for (step, title) in titles.enumerated() {
        var container = current
        if step > 0, let submenu = children(current).first(where: { text($0, kAXRoleAttribute) == kAXMenuRole }) {
            container = submenu
        }
        guard let item = children(container).first(where: { text($0, kAXTitleAttribute) == title }) else {
            let available = children(container).map { text($0, kAXTitleAttribute) }
            throw Failure(message: "menu item \(title) not found; available: \(available)")
        }
        if step == titles.count - 1 {
            try press(item)
        } else {
            current = item
        }
    }
}

let keyCodes: [String: CGKeyCode] = [
    "return": 36, "enter": 76, "tab": 48, "space": 49, "delete": 51, "escape": 53,
    "left": 123, "right": 124, "down": 125, "up": 126, "home": 115, "end": 119, "f2": 120,
    "a": 0, "s": 1, "d": 2, "f": 3, "n": 45, "o": 31, "p": 35, "r": 15, "w": 13, "z": 6, "e": 14,
]

func postKey(_ pid: pid_t, code: CGKeyCode, flags: CGEventFlags) throws {
    guard let source = CGEventSource(stateID: .hidSystemState),
          let down = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: true),
          let up = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: false)
    else { throw Failure(message: "could not create key events") }
    down.flags = flags
    up.flags = flags
    down.postToPid(pid)
    up.postToPid(pid)
    usleep(20000)
}

func chord(_ pid: pid_t, _ spec: String) throws {
    var flags = CGEventFlags()
    var key = ""
    for part in spec.lowercased().split(separator: "+") {
        switch part {
        case "cmd": flags.insert(.maskCommand)
        case "shift": flags.insert(.maskShift)
        case "alt", "option": flags.insert(.maskAlternate)
        case "ctrl": flags.insert(.maskControl)
        default: key = String(part)
        }
    }
    guard let code = keyCodes[key] else { throw Failure(message: "unknown key \(key) in \(spec)") }
    try postKey(pid, code: code, flags: flags)
}

func typeText(_ pid: pid_t, _ value: String) throws {
    guard let source = CGEventSource(stateID: .hidSystemState) else { throw Failure(message: "no event source") }
    for character in value {
        if character == "\n" {
            try postKey(pid, code: 36, flags: [])
            continue
        }
        let units = Array(String(character).utf16)
        guard let down = CGEvent(keyboardEventSource: source, virtualKey: 0, keyDown: true),
              let up = CGEvent(keyboardEventSource: source, virtualKey: 0, keyDown: false)
        else { throw Failure(message: "could not create key events") }
        down.keyboardSetUnicodeString(stringLength: units.count, unicodeString: units)
        up.keyboardSetUnicodeString(stringLength: units.count, unicodeString: units)
        down.postToPid(pid)
        up.postToPid(pid)
        usleep(8000)
    }
}

func windowIds(_ pid: pid_t) -> [[String: Any]] {
    let list = (CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]]) ?? []
    return list.filter { ($0[kCGWindowOwnerPID as String] as? Int32) == pid && ($0[kCGWindowLayer as String] as? Int) == 0 }
        .map { ["id": $0[kCGWindowNumber as String] ?? 0, "name": $0[kCGWindowName as String] ?? ""] }
}

func parseQuery(_ args: ArraySlice<String>) throws -> (Query, [String: String]) {
    var query = Query()
    var extra: [String: String] = [:]
    var iterator = args.makeIterator()
    while let flag = iterator.next() {
        guard let value = iterator.next() else { throw Failure(message: "missing value for \(flag)") }
        switch flag {
        case "--id": query.identifier = value
        case "--name": query.name = value
        case "--role": query.role = value
        case "--index": query.index = Int(value) ?? 0
        default: extra[flag] = value
        }
    }
    return (query, extra)
}

func main() throws {
    let args = CommandLine.arguments
    guard args.count >= 3, let pid = pid_t(args[2]) else {
        throw Failure(message: "usage: ax <tree|find|press|set|focus|menu|key|type|activate|windows|trusted> <pid> [options]")
    }
    let command = args[1]
    let rest = args.dropFirst(3)
    if command == "windows" {
        emit(windowIds(pid))
        return
    }
    let app = try application(pid)
    switch command {
    case "tree":
        let (_, extra) = try parseQuery(rest)
        let depth = Int(extra["--depth"] ?? "60") ?? 60
        for node in everything(app, includeMenus: extra["--menus"] == "yes", maxDepth: depth) {
            emit(describe(node))
        }
    case "find":
        let (query, _) = try parseQuery(rest)
        let found = everything(app, includeMenus: false, maxDepth: 60).filter { matches($0.element, query) }
        for node in found { emit(describe(node)) }
        if found.isEmpty { throw Failure(message: "no element matches \(query)") }
    case "press":
        let (query, _) = try parseQuery(rest)
        let node = try locate(app, query)
        try press(node.element)
        emit(describe(node))
    case "set":
        let (query, extra) = try parseQuery(rest)
        guard let value = extra["--value"] else { throw Failure(message: "set needs --value") }
        let node = try locate(app, query)
        try check(AXUIElementSetAttributeValue(node.element, kAXValueAttribute as CFString, value as CFString), "set AXValue")
        emit(describe(node))
    case "focus":
        let (query, _) = try parseQuery(rest)
        let node = try locate(app, query)
        try check(AXUIElementSetAttributeValue(node.element, kAXFocusedAttribute as CFString, kCFBooleanTrue), "set AXFocused")
        emit(describe(node))
    case "menu":
        try menu(app, Array(rest))
        emit(["menu": Array(rest)])
    case "key":
        for spec in rest { try chord(pid, spec) }
        emit(["keys": Array(rest)])
    case "type":
        try typeText(pid, rest.joined(separator: " "))
        emit(["typed": rest.joined(separator: " ")])
    case "activate":
        guard let running = NSRunningApplication(processIdentifier: pid), running.activate() else {
            throw Failure(message: "could not activate pid \(pid)")
        }
        emit(["activated": Int(pid)])
    default:
        throw Failure(message: "unknown command \(command)")
    }
}

do {
    try main()
} catch let failure as Failure {
    FileHandle.standardError.write((failure.message + "\n").data(using: .utf8)!)
    exit(1)
}
