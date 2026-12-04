#if os(macOS)
import AppKit
import Foundation
@testable import HerderKit
import SwiftUI
import Testing

@MainActor struct PassageCommentScreenshotTests {
    @Test(arguments: [false, true], [390.0, 680.0])
    func pendingComments(dark: Bool, width: Double) throws {
        let comments = PassageComments()
        let quote = "Keep the original passage in the prompt."
        comments.items = [PassageComment(message: "reply", segment: "0/text",
                                        range: NSRange(location: 0, length: quote.utf16.count),
                                        quote: quote, comment: "Please add a test for this.")]
        let content = VStack(alignment: .leading, spacing: 16) {
            MarkdownText(text: quote + "\n\nThe chip can shorten a long quote without losing its contents.")
                .environment(\.commentMessage, "reply")
            PassageCommentField(quote: quote, submit: { _ in }, cancel: {})
            ComposerBox(text: .constant("Please revise the explanation."), images: .constant([]), files: .constant([]),
                        placeholder: "Ask for changes", models: [],
                        current: ModelCatalog.Choice(provider: "claude", model: ""), mode: nil, running: false,
                        choose: { _ in }, setMode: { _ in }, send: {}, stop: {}) {
                Text("Local draft")
            }
            .environment(\.focusesPrompt, false)
        }
        .padding(16).frame(width: width, height: 560, alignment: .topLeading)
        .background(Theme.canvas)
        .environment(\.passageComments, comments)
        .environment(\.colorScheme, dark ? .dark : .light)
        let host = NSHostingView(rootView: content)
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: width, height: 560),
                              styleMask: [.borderless], backing: .buffered, defer: false)
        window.contentView = host
        window.orderFront(nil)
        defer { window.orderOut(nil) }
        host.layoutSubtreeIfNeeded()
        RunLoop.main.run(until: Date().addingTimeInterval(0.2))
        let rep = try #require(host.bitmapImageRepForCachingDisplay(in: host.bounds))
        host.cacheDisplay(in: host.bounds, to: rep)
        let png = try #require(rep.representation(using: .png, properties: [:]))
        let name = "passage-comments-\(Int(width))-\(dark ? "dark" : "light").png"
        Attachment.record(png, named: name)
        if let dir = ProcessInfo.processInfo.environment["HERDER_SCREENSHOT_DIR"] {
            try png.write(to: URL(fileURLWithPath: dir).appendingPathComponent(name))
        }
    }
}
#endif
