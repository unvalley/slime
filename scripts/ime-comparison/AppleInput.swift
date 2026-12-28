// AppKit must dispatch to a key window. Send events only to this client's
// input context, never to the global event stream or the user's document.
import AppKit
import Carbon

let app = NSApplication.shared
let activity = ProcessInfo.processInfo.beginActivity(
    options: .userInitiatedAllowingIdleSystemSleep, reason: "Local IME comparison"
)
let window = NSWindow(
    contentRect: NSRect(x: -10000, y: -10000, width: 500, height: 60),
    styleMask: .titled, backing: .buffered, defer: false
)
let view = NSTextView(frame: NSRect(x: 0, y: 0, width: 500, height: 60))
view.isRichText = false
view.isContinuousSpellCheckingEnabled = false
view.isAutomaticTextReplacementEnabled = false
view.isAutomaticSpellingCorrectionEnabled = false
view.isAutomaticTextCompletionEnabled = false
view.allowsUndo = false
window.contentView = view
let context = view.inputContext!
let apple = "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese"
let keyCodes: [Character: Int] = [
    "\u{1b}": kVK_Escape, "a": kVK_ANSI_A, "b": kVK_ANSI_B, "c": kVK_ANSI_C,
    "d": kVK_ANSI_D, "e": kVK_ANSI_E, "f": kVK_ANSI_F,
    "g": kVK_ANSI_G, "h": kVK_ANSI_H, "i": kVK_ANSI_I,
    "j": kVK_ANSI_J, "k": kVK_ANSI_K, "l": kVK_ANSI_L,
    "m": kVK_ANSI_M, "n": kVK_ANSI_N, "o": kVK_ANSI_O,
    "p": kVK_ANSI_P, "q": kVK_ANSI_Q, "r": kVK_ANSI_R,
    "s": kVK_ANSI_S, "t": kVK_ANSI_T, "u": kVK_ANSI_U,
    "v": kVK_ANSI_V, "w": kVK_ANSI_W, "x": kVK_ANSI_X,
    "y": kVK_ANSI_Y, "z": kVK_ANSI_Z, ",": kVK_ANSI_Comma,
    "-": kVK_ANSI_Minus, " ": kVK_Space, "\t": kVK_Tab,
]

enum ProbeError: Error {
    case lostFocus, sourceUnavailable, unexpectedInput, noComposition
}

func settle(_ seconds: Double) {
    RunLoop.current.run(until: Date().addingTimeInterval(seconds))
}

func send(_ key: Character) throws {
    guard app.isActive, window.isKeyWindow, window.firstResponder === view,
          NSTextInputContext.current === context, context.selectedKeyboardInputSource == apple
    else { throw ProbeError.lostFocus }
    guard let code = keyCodes[key],
          let cg = CGEvent(keyboardEventSource: nil, virtualKey: CGKeyCode(code), keyDown: true)
    else { throw ProbeError.unexpectedInput }
    cg.flags = []
    guard let event = NSEvent(cgEvent: cg) else { throw ProbeError.unexpectedInput }
    _ = context.handleEvent(event)
}

func typeKeys(_ keys: String) throws {
    context.discardMarkedText()
    if view.hasMarkedText() { view.unmarkText() }
    view.string = ""
    view.setSelectedRange(NSRange(location: 0, length: 0))
    for key in keys { try send(key) }
    if !view.hasMarkedText() { settle(0.12) }
    guard view.hasMarkedText() else { throw ProbeError.noComposition }
}

func capture() throws {
    let data = try Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[1]))
    let inputs = try JSONDecoder().decode([[String]].self, from: data)
    var rows: [[String]] = []
    let predictions = CommandLine.arguments.dropFirst(4).first == "--predictions"
    let livePause = CommandLine.arguments.dropFirst(4).first == "--live-pause"
    let start = Date()
    for input in inputs {
        try autoreleasepool {
            do {
                try typeKeys(input[0])
            } catch ProbeError.noComposition {
                // A busy input server can briefly stop returning marked text.
                // Retry the whole row once, never just the last key.
                settle(0.5)
                do {
                    try typeKeys(input[0])
                } catch ProbeError.noComposition {
                    guard !predictions, !view.string.isEmpty, input[1].isEmpty else { throw ProbeError.noComposition }
                    FileHandle.standardError.write(Data("No marked text at row \(rows.count + 1) after retry\n".utf8))
                }
            }
            if predictions {
                // The candidate window arrives asynchronously. Tab before it
                // appears can enter ordinary conversion or leave text unchanged.
                settle(0.40)
                let initial = view.string
                var candidates: [String] = []
                for _ in 0..<3 {
                    try send("\t")
                    settle(0.025)
                    let candidate = view.string
                    if candidate == initial || candidates.contains(candidate) { break }
                    candidates.append(candidate)
                }
                rows.append([input[0], input[1], initial] + candidates)
                // Do not confirm a prediction or use it as the next context.
                if view.hasMarkedText() { try send("\u{1b}") }
                if view.hasMarkedText() { try send("\u{1b}") }
                return
            }
            let live = view.string
            if livePause {
                settle(1.0)
                guard app.isActive, window.isKeyWindow, window.firstResponder === view,
                      context.selectedKeyboardInputSource == apple else { throw ProbeError.lostFocus }
                rows.append([input[0], input[1], live, view.string])
                if view.hasMarkedText() { try send("\u{1b}") }
                if view.hasMarkedText() { try send("\u{1b}") }
                return
            }
            try send(" ")
            let space = view.string
            var tab = ""
            if !input[1].isEmpty {
                try typeKeys(input[1])
                settle(0.15)
                let initial = view.string
                try send("\t")
                if view.string != initial { tab = view.string }
            }
            rows.append([input[0], input[1], live, space, tab])
        }
        if rows.count.isMultiple(of: 10) {
            FileHandle.standardError.write(Data("Captured \(rows.count) in \(Date().timeIntervalSince(start)) s\n".utf8))
            try JSONEncoder().encode(rows).write(to: URL(fileURLWithPath: CommandLine.arguments[2]), options: .atomic)
        }
        settle(0.003)
    }
    try JSONEncoder().encode(rows).write(to: URL(fileURLWithPath: CommandLine.arguments[2]), options: .atomic)
}

func finish(_ error: Error? = nil) {
    context.discardMarkedText()
    if view.hasMarkedText() { view.unmarkText() }
    if context.selectedKeyboardInputSource == apple {
        context.selectedKeyboardInputSource = CommandLine.arguments[3]
        settle(0.1)
    }
    if let error { FileHandle.standardError.write(Data("Apple IME probe failed: \(error)\n".utf8)) }
    window.orderOut(nil)
    ProcessInfo.processInfo.endActivity(activity)
    app.terminate(nil)
}

window.makeKeyAndOrderFront(nil)
window.makeFirstResponder(view)
DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) {
    let filter = [kTISPropertyInputSourceID: apple] as CFDictionary
    guard app.isActive, window.isKeyWindow,
          let sources = TISCreateInputSourceList(filter, false)?.takeRetainedValue() as? [TISInputSource],
          let source = sources.first, TISSelectInputSource(source) == noErr
    else { return finish(ProbeError.sourceUnavailable) }
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) {
        do {
            try capture()
            finish()
        } catch { finish(error) }
    }
}
app.run()
