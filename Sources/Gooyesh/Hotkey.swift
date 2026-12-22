import AppKit
import CoreGraphics

/// A user-defined push-to-talk key: either a key with optional modifiers (e.g. ⌥Space, F13)
/// or a single modifier key on its own (e.g. right Option).
struct Hotkey: Codable, Equatable {
    var keyCode: UInt16
    var modifiers: UInt64
    var isModifierOnly: Bool
    var display: String

    static let `default` = Hotkey(keyCode: 61, modifiers: 0, isModifierOnly: true, display: "Option راست (⌥)")

    static let relevantFlags: CGEventFlags = [.maskCommand, .maskAlternate, .maskControl, .maskShift]

    /// Device-dependent flag bits that tell left and right modifier keys apart.
    static func deviceMask(for keyCode: UInt16) -> UInt64? {
        switch keyCode {
        case 59: return 0x0000_0001 // left control
        case 62: return 0x0000_2000 // right control
        case 56: return 0x0000_0002 // left shift
        case 60: return 0x0000_0004 // right shift
        case 55: return 0x0000_0008 // left command
        case 54: return 0x0000_0010 // right command
        case 58: return 0x0000_0020 // left option
        case 61: return 0x0000_0040 // right option
        case 63: return CGEventFlags.maskSecondaryFn.rawValue
        default: return nil
        }
    }

    static func isModifierKey(_ keyCode: UInt16) -> Bool { deviceMask(for: keyCode) != nil }

    static func isModifierDown(_ keyCode: UInt16, flags: CGEventFlags) -> Bool {
        guard let mask = deviceMask(for: keyCode) else { return false }
        return flags.rawValue & mask != 0
    }

    func modifiersMatch(_ flags: CGEventFlags) -> Bool {
        flags.intersection(Hotkey.relevantFlags).rawValue == modifiers
    }

    var isRiskyPlainKey: Bool {
        guard !isModifierOnly, modifiers == 0 else { return false }
        let functionKeys: Set<UInt16> = [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, 105, 107, 113, 106, 64, 79, 80, 90]
        return !functionKeys.contains(keyCode)
    }

    static func modifierName(_ keyCode: UInt16) -> String {
        switch keyCode {
        case 59: return "Control چپ (⌃)"
        case 62: return "Control راست (⌃)"
        case 56: return "Shift چپ (⇧)"
        case 60: return "Shift راست (⇧)"
        case 55: return "Command چپ (⌘)"
        case 54: return "Command راست (⌘)"
        case 58: return "Option چپ (⌥)"
        case 61: return "Option راست (⌥)"
        case 63: return "Fn"
        default: return "کلید \(keyCode)"
        }
    }

    static func modifierSymbols(_ raw: UInt64) -> String {
        let f = CGEventFlags(rawValue: raw)
        var s = ""
        if f.contains(.maskControl) { s += "⌃" }
        if f.contains(.maskAlternate) { s += "⌥" }
        if f.contains(.maskShift) { s += "⇧" }
        if f.contains(.maskCommand) { s += "⌘" }
        return s
    }

    static func keyName(_ keyCode: UInt16, characters: String?) -> String {
        let special: [UInt16: String] = [
            49: "Space", 36: "Return", 48: "Tab", 51: "Delete", 53: "Esc", 117: "⌦",
            123: "←", 124: "→", 125: "↓", 126: "↑", 115: "Home", 119: "End", 116: "Page Up", 121: "Page Down",
            122: "F1", 120: "F2", 99: "F3", 118: "F4", 96: "F5", 97: "F6", 98: "F7", 100: "F8",
            101: "F9", 109: "F10", 103: "F11", 111: "F12", 105: "F13", 107: "F14", 113: "F15",
            106: "F16", 64: "F17", 79: "F18", 80: "F19", 90: "F20",
        ]
        if let name = special[keyCode] { return name }
        if let c = characters?.trimmingCharacters(in: .whitespacesAndNewlines), !c.isEmpty { return c.uppercased() }
        return "کلید \(keyCode)"
    }

    static func cgFlags(from ns: NSEvent.ModifierFlags) -> UInt64 {
        var f: CGEventFlags = []
        if ns.contains(.command) { f.insert(.maskCommand) }
        if ns.contains(.option) { f.insert(.maskAlternate) }
        if ns.contains(.control) { f.insert(.maskControl) }
        if ns.contains(.shift) { f.insert(.maskShift) }
        return f.rawValue
    }
}

/// Watches the keyboard globally with a CGEventTap and reports press/release of the hotkey.
/// Needs the Accessibility permission. Runs on the main run loop.
final class HotkeyMonitor {
    var hotkey: Hotkey = .default
    var suspended = false
    var onPress: (() -> Void)?
    var onRelease: (() -> Void)?
    var onCancel: (() -> Void)?

    private var tap: CFMachPort?
    private var source: CFRunLoopSource?
    private var active = false

    var isRunning: Bool { tap != nil }

    func start() -> Bool {
        if tap != nil { return true }
        let types: [CGEventType] = [.keyDown, .keyUp, .flagsChanged]
        let mask = types.reduce(CGEventMask(0)) { $0 | (CGEventMask(1) << $1.rawValue) }
        let callback: CGEventTapCallBack = { _, type, event, refcon in
            guard let refcon else { return Unmanaged.passUnretained(event) }
            let monitor = Unmanaged<HotkeyMonitor>.fromOpaque(refcon).takeUnretainedValue()
            return monitor.handle(type: type, event: event)
        }
        guard let tap = CGEvent.tapCreate(
            tap: .cgSessionEventTap,
            place: .headInsertEventTap,
            options: .defaultTap,
            eventsOfInterest: mask,
            callback: callback,
            userInfo: Unmanaged.passUnretained(self).toOpaque()
        ) else { return false }
        let source = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, tap, 0)
        CFRunLoopAddSource(CFRunLoopGetMain(), source, .commonModes)
        CGEvent.tapEnable(tap: tap, enable: true)
        self.tap = tap
        self.source = source
        return true
    }

    func stop() {
        if let tap { CGEvent.tapEnable(tap: tap, enable: false) }
        if let source { CFRunLoopRemoveSource(CFRunLoopGetMain(), source, .commonModes) }
        tap = nil
        source = nil
        active = false
    }

    private func fire(_ action: (() -> Void)?) {
        DispatchQueue.main.async { action?() }
    }

    private func handle(type: CGEventType, event: CGEvent) -> Unmanaged<CGEvent>? {
        let pass = Unmanaged.passUnretained(event)
        if type == .tapDisabledByTimeout || type == .tapDisabledByUserInput {
            if let tap { CGEvent.tapEnable(tap: tap, enable: true) }
            return pass
        }
        if suspended { return pass }

        let keyCode = UInt16(event.getIntegerValueField(.keyboardEventKeycode))
        let flags = event.flags

        if hotkey.isModifierOnly {
            if type == .flagsChanged && keyCode == hotkey.keyCode {
                let down = Hotkey.isModifierDown(keyCode, flags: flags)
                if down && !active {
                    active = true
                    fire(onPress)
                } else if !down && active {
                    active = false
                    fire(onRelease)
                }
            } else if type == .keyDown && active {
                // The modifier is being used as part of a normal shortcut: give up this recording.
                active = false
                fire(onCancel)
            }
            return pass
        }

        if type == .keyDown && keyCode == hotkey.keyCode && (active || hotkey.modifiersMatch(flags)) {
            let isRepeat = event.getIntegerValueField(.keyboardEventAutorepeat) != 0
            if !active && !isRepeat {
                active = true
                fire(onPress)
            }
            return nil
        }
        if type == .keyUp && keyCode == hotkey.keyCode && active {
            active = false
            fire(onRelease)
            return nil
        }
        return pass
    }
}
