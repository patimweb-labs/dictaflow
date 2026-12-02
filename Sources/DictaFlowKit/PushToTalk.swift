import AppKit
import ApplicationServices
import CoreGraphics
import Foundation

/// Hold-to-talk into whatever app is in front: a modifier key starts the recording,
/// releasing it types the transcript into the focused text field.
public enum TriggerKey: String, CaseIterable, Identifiable, Sendable {
    case rightOption
    case leftOption
    case fn
    case rightCommand

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .rightOption: return "Rechte ⌥"
        case .leftOption: return "Linke ⌥"
        case .fn: return "Fn"
        case .rightCommand: return "Rechte ⌘"
        }
    }

    var keyCode: UInt16 {
        switch self {
        case .leftOption: return 58
        case .rightOption: return 61
        case .fn: return 63
        case .rightCommand: return 54
        }
    }

    /// The modifier this key sets — used to tell a lone press from a shortcut.
    var flag: NSEvent.ModifierFlags {
        switch self {
        case .rightOption, .leftOption: return .option
        case .rightCommand: return .command
        case .fn: return .function
        }
    }

    /// Whether the modifier is down right now, according to the window server. Used
    /// to recover from a release we never saw (sleep, secure input, a fast app switch).
    /// Deliberately the generic flag, not the left/right device bit: third-party
    /// keyboards and remappers do not always set the device bits, and a false "up"
    /// here would end every take after a second.
    public var isPhysicallyDown: Bool {
        let flags = CGEventSource.flagsState(.combinedSessionState)
        switch self {
        case .rightOption, .leftOption: return flags.contains(.maskAlternate)
        case .rightCommand: return flags.contains(.maskCommand)
        case .fn: return flags.contains(.maskSecondaryFn)
        }
    }

    /// `nil` when the event is not about this key, otherwise the new pressed state.
    func pressed(_ event: NSEvent) -> Bool? {
        guard event.type == .flagsChanged, event.keyCode == keyCode else { return nil }
        switch self {
        case .rightOption, .leftOption: return event.modifierFlags.contains(.option)
        case .rightCommand: return event.modifierFlags.contains(.command)
        case .fn: return event.modifierFlags.contains(.function)
        }
    }
}

public final class PushToTalk {
    public enum CancelReason: Sendable {
        /// Esc while holding: the user wants the take gone.
        case escape
        /// Another key while holding: the trigger was part of a shortcut (⌥L for @
        /// on a German keyboard), not a dictation. Dropped without a word.
        case chord
    }

    public var onPress: (() -> Void)?
    public var onRelease: (() -> Void)?
    public var onCancel: ((CancelReason) -> Void)?

    private var globalMonitor: Any?
    private var localMonitor: Any?
    private var key: TriggerKey = .rightOption
    private var down = false
    private let lock = NSLock()

    public init() {}

    /// Watching modifier keys system-wide needs Accessibility trust; without it the
    /// global monitor simply never fires (no error is reported by the system).
    public static var isTrusted: Bool { AXIsProcessTrusted() }

    public static func requestTrust() {
        let prompt = kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String
        _ = AXIsProcessTrustedWithOptions([prompt: true] as CFDictionary)
    }

    public static func openAccessibilitySettings() {
        let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")!
        NSWorkspace.shared.open(url)
    }

    public func start(key: TriggerKey) {
        // Re-arming every time is not only wasteful, it is dangerous: removing the
        // monitor from inside a SwiftUI button action frees it while AppKit is still
        // dispatching that event (crash: "message sent to deallocated object").
        if globalMonitor != nil, self.key == key { return }
        stop()
        self.key = key
        let mask: NSEvent.EventTypeMask = [.flagsChanged, .keyDown]
        globalMonitor = NSEvent.addGlobalMonitorForEvents(matching: mask) { [weak self] event in
            self?.handle(event)
        }
        // The global monitor does not see events while this app is frontmost.
        localMonitor = NSEvent.addLocalMonitorForEvents(matching: mask) { [weak self] event in
            self?.handle(event)
            return event
        }
    }

    public func stop() {
        if let globalMonitor { NSEvent.removeMonitor(globalMonitor) }
        if let localMonitor { NSEvent.removeMonitor(localMonitor) }
        globalMonitor = nil
        localMonitor = nil
        lock.lock()
        down = false
        lock.unlock()
    }

    private func handle(_ event: NSEvent) {
        if event.type == .keyDown {
            lock.lock()
            let held = down
            down = false
            lock.unlock()
            guard held else { return }
            onCancel?(event.keyCode == 53 ? .escape : .chord)
            return
        }
        guard let pressed = key.pressed(event) else {
            // Another modifier joined while the trigger is held: a shortcut, not a take.
            if event.type == .flagsChanged {
                let others = event.modifierFlags
                    .intersection([.command, .control, .shift, .option, .function])
                    .subtracting(key.flag)
                lock.lock()
                let held = down
                if held, !others.isEmpty { down = false }
                lock.unlock()
                if held, !others.isEmpty { onCancel?(.chord) }
            }
            return
        }
        if pressed {
            // Trigger pressed while other modifiers are already down: a shortcut.
            let others = event.modifierFlags
                .intersection([.command, .control, .shift, .function, .option])
                .subtracting(key.flag)
            if !others.isEmpty { return }
        }
        lock.lock()
        let changed = pressed != down
        down = pressed
        lock.unlock()
        guard changed else { return }
        if pressed { onPress?() } else { onRelease?() }
    }

    /// Forgets the held state — after the watchdog found the key already up.
    public func reset() {
        lock.lock()
        down = false
        lock.unlock()
    }

    // MARK: - Typing into the frontmost app

    /// Puts the transcript on the pasteboard and presses ⌘V in the frontmost app,
    /// then restores whatever was on the pasteboard before. This is the route that
    /// works in editors, browsers and Electron apps alike.
    public static func insert(_ text: String, restoreClipboardAfter delay: TimeInterval = 0.6) {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }

        let pasteboard = NSPasteboard.general
        // Save the old contents as raw data per type. NSPasteboardItem does not
        // implement copyWithZone:, so asking an item for `copy()` raises
        // doesNotRecognizeSelector and takes the app down.
        let saved: [[NSPasteboard.PasteboardType: Data]] = (pasteboard.pasteboardItems ?? []).map { item in
            var contents: [NSPasteboard.PasteboardType: Data] = [:]
            for type in item.types {
                if let data = item.data(forType: type) { contents[type] = data }
            }
            return contents
        }

        pasteboard.clearContents()
        pasteboard.setString(trimmed, forType: .string)
        let ours = pasteboard.changeCount
        pressCommandV()

        guard !saved.isEmpty else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + delay) {
            // The user copied something in the meantime: theirs wins over the old one.
            guard pasteboard.changeCount == ours else { return }
            pasteboard.clearContents()
            let restored = saved.map { contents -> NSPasteboardItem in
                let item = NSPasteboardItem()
                for (type, data) in contents { item.setData(data, forType: type) }
                return item
            }
            if !restored.isEmpty { pasteboard.writeObjects(restored) }
        }
    }

    /// Apps that ignore a synthetic ⌘V: a terminal forwards the paste to whatever
    /// shell or TUI is running inside it, and some custom apps simply have no paste
    /// handler for foreign events. For those, the text is typed character by character.
    public static func prefersTyping(bundleID: String?) -> Bool {
        guard let bundleID else { return false }
        let typingPreferred = [
            "com.apple.Terminal", "com.googlecode.iterm2", "dev.warp.Warp",
            "io.alacritty", "net.kovidgoyal.kitty", "com.mitchellh.ghostty",
            "co.zeit.hyper", "com.github.wez.wezterm", "dev.herdr.app",
        ]
        return typingPreferred.contains(bundleID) || bundleID.hasPrefix("dev.herdr.")
    }

    /// Types the text as Unicode key events, in small chunks so no surrogate pair is
    /// split. Slower than pasting, but it goes through the same path as real typing.
    public static func type(_ text: String, settle: TimeInterval = 0.0) {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        guard let source = CGEventSource(stateID: .combinedSessionState) else { return }
        if settle > 0 { usleep(useconds_t(settle * 1_000_000)) }

        var chunk: [UTF16.CodeUnit] = []
        chunk.reserveCapacity(32)

        func flush() {
            guard !chunk.isEmpty else { return }
            var units = chunk
            if let down = CGEvent(keyboardEventSource: source, virtualKey: 0, keyDown: true) {
                down.keyboardSetUnicodeString(stringLength: units.count, unicodeString: &units)
                down.post(tap: .cghidEventTap)
            }
            if let up = CGEvent(keyboardEventSource: source, virtualKey: 0, keyDown: false) {
                up.keyboardSetUnicodeString(stringLength: units.count, unicodeString: &units)
                up.post(tap: .cghidEventTap)
            }
            chunk.removeAll(keepingCapacity: true)
            usleep(9_000)
        }

        // Small bursts: terminals and TUIs drop or reorder long unicode runs.
        var charactersInChunk = 0
        for character in trimmed {
            chunk.append(contentsOf: String(character).utf16)
            charactersInChunk += 1
            if charactersInChunk >= 6 { flush(); charactersInChunk = 0 }
        }
        flush()
    }

    /// Presses Return in the frontmost app — for terminals, this is what turns a
    /// dictated command into an executed one. Blocks, so call it off the main thread.
    public static func pressReturn(after delay: TimeInterval) {
        if delay > 0 { usleep(useconds_t(delay * 1_000_000)) }
        guard let source = CGEventSource(stateID: .combinedSessionState) else { return }
        for isDown in [true, false] {
            guard let event = CGEvent(keyboardEventSource: source, virtualKey: 36, keyDown: isDown) else { continue }
            event.post(tap: .cghidEventTap)
            usleep(12_000)
        }
    }

    /// Frontmost app as the system sees it — for the log, when insertion lands nowhere.
    public static var frontmostDescription: String {
        guard let app = NSWorkspace.shared.frontmostApplication else { return "?" }
        return "\(app.localizedName ?? "?") (\(app.bundleIdentifier ?? "?"))"
    }

    /// Brings an app to the front and waits until it really is frontmost.
    ///
    /// `NSRunningApplication.activate` is ignored when the calling app is in the
    /// background — which is exactly our situation during push-to-talk. Setting the
    /// Accessibility attribute kAXFrontmost does work (we already have that
    /// permission), with LaunchServices as a second attempt.
    /// Blocks; call it off the main thread.
    @discardableResult
    public static func activateAndWait(_ app: NSRunningApplication, timeout: TimeInterval = 1.5) -> Bool {
        if NSWorkspace.shared.frontmostApplication?.processIdentifier == app.processIdentifier {
            return true
        }

        // Measured on macOS 26: both NSRunningApplication.activate and the Accessibility
        // kAXFrontmost attribute are ignored when they come from our own process — the
        // app only comes forward after we quit. LaunchServices' `open -b` does work,
        // because the activation request then comes from a separate, well-behaved
        // LaunchServices client instead of from us.
        activateViaOpen(app)
        if waitForFront(app, timeout: timeout) { return true }

        let element = AXUIElementCreateApplication(app.processIdentifier)
        AXUIElementSetAttributeValue(element, kAXFrontmostAttribute as CFString, kCFBooleanTrue)
        app.activate(options: [.activateAllWindows])
        return waitForFront(app, timeout: 0.8)
    }

    private static func activateViaOpen(_ app: NSRunningApplication) {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/open")
        if let bundleID = app.bundleIdentifier {
            process.arguments = ["-b", bundleID]
        } else if let url = app.bundleURL {
            process.arguments = ["-a", url.path]
        } else {
            return
        }
        do {
            try process.run()
            process.waitUntilExit()
        } catch {
            AppLog.write("activate: open failed \(error.localizedDescription)")
        }
    }

    private static func waitForFront(_ app: NSRunningApplication, timeout: TimeInterval) -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            usleep(40_000)
            if NSWorkspace.shared.frontmostApplication?.processIdentifier == app.processIdentifier {
                return true
            }
        }
        return false
    }

    private static func pressCommandV() {
        let source = CGEventSource(stateID: .combinedSessionState)
        // Slight delay: some apps are still finishing their key-up when we post.
        usleep(12_000)
        for isDown in [true, false] {
            guard let event = CGEvent(keyboardEventSource: source, virtualKey: 9, keyDown: isDown) else { continue }
            event.flags = .maskCommand
            event.post(tap: .cghidEventTap)
        }
    }
}
