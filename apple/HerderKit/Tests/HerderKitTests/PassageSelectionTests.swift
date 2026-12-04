#if os(macOS)
import AppKit
import Herder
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
        var attributed = AttributedString("first second third")
        let second = attributed.range(of: "second")!
        attributed[second].backgroundColor = .yellow
        let root = TranscriptText(string: attributed)
            .environment(\.passageComments, comments)
            .environment(\.commentMessage, assistant ? "reply" : nil)
            .environment(\.commentSegment, "0")
            .environment(\.messageText, "first second third")
            .frame(width: 400, height: 100)
        let host = NSHostingView(rootView: root)
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 400, height: 100),
                              styleMask: [.borderless], backing: .buffered, defer: false)
        let scroll = NSScrollView(frame: window.contentView!.bounds)
        scroll.documentView = host
        window.contentView = scroll
        window.orderFront(nil)
        defer { window.orderOut(nil) }
        host.layoutSubtreeIfNeeded()
        RunLoop.main.run(until: Date().addingTimeInterval(0.1))
        let view = try #require(textView(in: host))
        #expect(view.isSelectable)
        #expect(!view.isEditable)
        #expect((view.textStorage?.attribute(.underlineStyle, at: 6, effectiveRange: nil) != nil) == assistant)
        #expect(view.textStorage?.attribute(.backgroundColor, at: 0, effectiveRange: nil) == nil)
        #expect(view.textStorage?.attribute(.backgroundColor, at: 6, effectiveRange: nil) as? NSColor == NSColor(Color.yellow))
        window.makeFirstResponder(view)
        view.setSelectedRange(NSRange(location: 6, length: 6))
        // The real selection delegate must enable the command synchronously.
        #expect((comments.selectionAction != nil) == assistant)
        let event = try #require(NSEvent.mouseEvent(with: .rightMouseDown, location: .zero, modifierFlags: [],
                                                  timestamp: 0, windowNumber: window.windowNumber,
                                                  context: nil, eventNumber: 0, clickCount: 1, pressure: 0))
        let menu = try #require(view.delegate?.textView?(view, menu: NSMenu(), for: event, at: 6))
        #expect(menu.items.contains { $0.title == "Comment" } == assistant)
        // Drag notifications do not mount an overlay; mouse-up does.
        #expect(window.childWindows?.isEmpty ?? true)
        let selectable = try #require(view as? CodeCopyTextView)
        selectable.updateCommentButton()
        #expect((window.childWindows?.isEmpty == false) == assistant)
        if assistant, let panel = window.childWindows?.first {
            let last = view.firstRect(forCharacterRange: NSRange(location: 11, length: 1), actualRange: nil)
            #expect(panel.frame.maxY < last.minY)
        }
        NotificationCenter.default.post(name: NSView.boundsDidChangeNotification, object: scroll.contentView)
        #expect(window.childWindows?.isEmpty ?? true)
        selectable.updateCommentButton()
        #expect((window.childWindows?.isEmpty == false) == assistant)
        view.setFrameOrigin(NSPoint(x: view.frame.minX, y: view.frame.minY + 1))
        #expect(window.childWindows?.isEmpty ?? true)
        view.setSelectedRange(NSRange(location: 5, length: 1))

        #expect(comments.selectionAction == nil)
        let blankMenu = try #require(view.delegate?.textView?(view, menu: NSMenu(), for: event, at: 5))
        #expect(!blankMenu.items.contains { $0.title == "Comment" })
        comments.remove(comments.items[0].id)
        RunLoop.main.run(until: Date().addingTimeInterval(0.1))
        #expect(view.textStorage?.attribute(.underlineStyle, at: 6, effectiveRange: nil) == nil)
    }

    @Test(arguments: [true, false])
    func onlyADrivableSessionOffersPassageComments(paired: Bool) async throws {
        guard case .opened(let fleet) = Profile.open(at: temporaryProfile(), client: "test") else {
            throw CancellationError()
        }
        var hub = machine("hub", name: "Hub", sessions: ["01A"], hosts: [
            FleetHost(hostId: "worker", hostName: "Worker", online: false, lastSeen: "2026-01-01T00:00:00Z"),
        ])
        hub.sessions[0].hostId = "worker"
        fleet.setMachinesForTesting(paired ? [machine("worker", name: "Worker", sessions: ["01A"])] : [hub])
        var script = Script(host: paired ? "worker" : "hub")
        let quote = "Check this passage"
        let events = [script.event(created()), script.event(.turnStarted(turnId: "t")),
                      script.event(.itemAdded(item: Item(agentMessage: nil, parentCallId: nil, id: "m", turnId: "t",
                                                         body: .assistantMessage(text: quote)))),
                      script.event(.turnCompleted(turnId: "t", usage: nil))]
        fleet.applyForTesting(SessionUpdate(events: events, streaming: []), to: script.key)
        let key = script.key
        let host = NSHostingView(rootView: NavigationStack { SessionView(fleet: fleet, key: key) })
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 800, height: 600),
                              styleMask: [.borderless], backing: .buffered, defer: false)
        window.contentView = host
        window.orderFront(nil)
        defer { window.orderOut(nil) }
        func passage(in node: NSView) -> CodeCopyTextView? {
            if let view = node as? CodeCopyTextView, view.string.contains(quote) { return view }
            return node.subviews.lazy.compactMap { passage(in: $0) }.first
        }
        _ = await eventually { passage(in: host) != nil }
        let view = try #require(passage(in: host))
        #expect((view.comment != nil) == paired)
    }

    private func textView(in view: NSView) -> NSTextView? {
        if let text = view as? NSTextView { return text }
        return view.subviews.lazy.compactMap { textView(in: $0) }.first
    }
}
#endif
