#if os(macOS)
import AppKit
import SwiftUI
import Testing
@testable import HerderKit

@MainActor struct PassageSelectionTests {
    @Test(arguments: [true, false])
    func onlyAssistantSelectionsOfferComments(assistant: Bool) throws {
        let comments = PassageComments()
        let quote = "second"
        comments.items = [PassageComment(message: "reply", segment: "0/text", range: NSRange(location: 6, length: 6),
                                        quote: quote, comment: "Explain")]
        let root = TranscriptText("first second third")
            .environment(\.passageComments, comments)
            .environment(\.commentMessage, assistant ? "reply" : nil)
            .environment(\.commentSegment, "0")
            .environment(\.messageText, "first second third")
            .frame(width: 400, height: 100)
        let host = NSHostingView(rootView: root)
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 400, height: 100),
                              styleMask: [.borderless], backing: .buffered, defer: false)
        window.contentView = host
        window.orderFront(nil)
        defer { window.orderOut(nil) }
        host.layoutSubtreeIfNeeded()
        RunLoop.main.run(until: Date().addingTimeInterval(0.1))
        let view = try #require(textView(in: host))
        #expect(view.isSelectable)
        #expect(!view.isEditable)
        #expect((view.textStorage?.attribute(.backgroundColor, at: 6, effectiveRange: nil) != nil) == assistant)
        #expect(view.textStorage?.attribute(.backgroundColor, at: 0, effectiveRange: nil) == nil)
        view.setSelectedRange(NSRange(location: 6, length: 6))
        let event = try #require(NSEvent.mouseEvent(with: .rightMouseDown, location: .zero, modifierFlags: [],
                                                  timestamp: 0, windowNumber: window.windowNumber,
                                                  context: nil, eventNumber: 0, clickCount: 1, pressure: 0))
        let menu = try #require(view.delegate?.textView?(view, menu: NSMenu(), for: event, at: 6))
        #expect(menu.items.contains { $0.title == "Comment" } == assistant)
        #expect(view.subviews.contains { ($0 as? NSButton)?.title == "Comment" } == assistant)
        comments.remove(comments.items[0].id)
        RunLoop.main.run(until: Date().addingTimeInterval(0.1))
        #expect(view.textStorage?.attribute(.backgroundColor, at: 6, effectiveRange: nil) == nil)
    }

    private func textView(in view: NSView) -> NSTextView? {
        if let text = view as? NSTextView { return text }
        return view.subviews.lazy.compactMap { textView(in: $0) }.first
    }
}
#endif
