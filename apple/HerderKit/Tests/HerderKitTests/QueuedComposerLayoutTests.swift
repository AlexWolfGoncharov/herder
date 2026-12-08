#if os(macOS)
import AppKit
import Herder
import SwiftUI
import Testing
@testable import HerderKit

/// The same in-memory session at a crowded Mac pane size and a normal window size.
/// HERDER_SCREENSHOT_DIR exports the PNGs, as the other HerderKit screenshot suites do.
@MainActor @Suite(.serialized) struct QueuedComposerLayoutTests {
    @Test(arguments: [CGSize(width: 442, height: 470), CGSize(width: 900, height: 700)])
    func queuedReportsAndAPlainDraftLeaveTheTranscriptVisible(size: CGSize) async throws {
        try await draw(size: size, crowded: true)
    }

    @Test func aShortComposerUsesOnlyTheHeightItNeeds() async throws {
        try await draw(size: CGSize(width: 900, height: 700), crowded: false)
    }

    @Test func aShortDraftKeepsTheQueuesOwnScrollEnabled() async throws {
        try await draw(size: CGSize(width: 900, height: 900), crowded: true, longDraft: false)
    }

    private func draw(size: CGSize, crowded: Bool, longDraft: Bool = true) async throws {
        let directory = temporaryProfile()
        defer { try? FileManager.default.removeItem(at: directory) }
        guard case .opened(let fleet) = Profile.open(at: directory, client: "test") else {
            throw CancellationError()
        }
        // A unique draft key never reads or replaces a person's existing draft. Remove only
        // this test's draft when the hosting view (and its save-on-disappear) is gone.
        var script = Script(UUID().uuidString, host: "layout-fixture")
        let key = script.key
        defer { PromptDrafts.shared.save(.init(text: "", images: []), for: PromptDrafts.key(key)) }
        let draft = crowded && longDraft
            ? (1...12).map { "Draft line \($0): keep the conversation visible." }.joined(separator: "\n")
            : "Keep this draft"
        PromptDrafts.shared.save(.init(text: draft, images: []), for: PromptDrafts.key(key))
        var worker = machine(key.hostId, name: "Worker", sessions: [key.sessionId])
        worker.sessions[0].status = .idle
        worker.sessions[0].queue = crowded ? (0..<10).map { index in
            QueuedPrompt(promptId: "q-\(index)", text: "Queued agent report \(index + 1)", images: 0, by: nil,
                         agentMessage: AgentMessage(senderSessionId: "child", messageId: "m-\(index)",
                                                    hopCount: 1, permissionCeiling: .ask))
        } : []
        fleet.setMachinesForTesting([worker])
        let report = """
        ## Agent reports ready for review

        The workers checked the session layout and queued their findings. Keep the transcript
        visible while reviewing the next instructions.

        - The first worker checked the narrow window.
        - The second worker checked the composer draft.
        - The third worker checked the queued reports.
        - All draft text must survive resizing.
        - Reports beyond the visible rows remain available by scrolling.

        ```swift
        let next = reports.first
        review(next)
        ```

        Ready for the next instructions.
        """
        let events = [
            script.event(created()),
            script.event(.titleChanged(title: "Review queued agent reports", source: .auto)),
            script.event(.turnStarted(turnId: "review")),
            script.event(.itemAdded(item: Item(agentMessage: nil, parentCallId: nil, id: "prompt", turnId: "review",
                                               body: .userMessage(text: "Review the queued reports before the next step.",
                                                                  attachments: [])))),
            script.event(.itemAdded(item: Item(agentMessage: nil, parentCallId: nil, id: "report", turnId: "review",
                                               body: .assistantMessage(text: report)))),
            script.event(.turnCompleted(turnId: "review", usage: nil)),
            script.event(.sessionStatusChanged(status: .idle, retryAt: nil)),
        ]
        fleet.applyForTesting(SessionUpdate(events: events, streaming: []), to: key)
        let host = NSHostingView(rootView: NavigationStack { SessionView(fleet: fleet, key: key) }
            .frame(width: size.width, height: size.height)
            .background(Theme.canvas).environment(\.colorScheme, .dark))
        host.appearance = NSAppearance(named: .darkAqua)
        host.frame = NSRect(origin: .zero, size: size)
        let window = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        window.contentView = host
        window.makeKeyAndOrderFront(nil)
        defer { window.orderOut(nil); window.contentView = nil }
        #expect(await eventually(within: 10) { views(ChipTextView.self, in: host).first?.string == draft })
        // Let the measured controls and the lazy transcript's end settle before capturing.
        for _ in 0..<20 {
            host.layoutSubtreeIfNeeded()
            drawSlice()
            try await Task.sleep(for: .milliseconds(100))
        }
        window.makeFirstResponder(nil)
        let fixture = crowded ? (longDraft ? "crowded" : "queue-short") : "short"
        let name = "\(fixture)-\(Int(size.width))x\(Int(size.height)).png"
        let rep = try #require(host.bitmapImageRepForCachingDisplay(in: host.bounds))
        host.cacheDisplay(in: host.bounds, to: rep)
        let png = try #require(rep.representation(using: .png, properties: [:]))
        Attachment.record(png, named: name)
        if let dir = ProcessInfo.processInfo.environment["HERDER_SCREENSHOT_DIR"] {
            try png.write(to: URL(fileURLWithPath: dir).appendingPathComponent(name))
        }
        // The transcript is the outer scroll containing rendered Markdown, rather than the
        // editor, the queue's list, or the new controls viewport.
        let text = try #require(views(NSTextView.self, in: host).first { !$0.isEditable && !$0.isFieldEditor })
        let transcript = try #require(text.enclosingScrollView)
        let height = transcript.contentView.bounds.height
        print("layout \(name): transcript=\(height), pane=\(size.height)")
        #expect(height >= 100, "The header and controls must leave a readable transcript")
        if crowded && longDraft {
            let editor = try #require(views(ChipTextView.self, in: host).first)
            var ancestor = editor.enclosingScrollView?.superview
            var controls: NSScrollView?
            while let view = ancestor {
                if let scroll = view as? NSScrollView { controls = scroll; break }
                ancestor = view.superview
            }
            let viewport = try #require(controls, "The crowded controls need their own scroll viewport")
            #expect(viewport.contentView.bounds.height <= size.height / 2 + 1)
        }
        if !crowded { #expect(height > size.height * 0.65) }
        #expect(views(ChipTextView.self, in: host).first?.string == draft)
        #expect(PromptDrafts.shared.load(PromptDrafts.key(key))?.text == draft)
        #expect(fleet.queue(of: key).count == (crowded ? 10 : 0))
        if crowded && !longDraft {
            // A fitting outer viewport must not disable the queue's nested list. Four reports
            // show at once; the remaining reports must still be reachable with the wheel.
            let lists = views(NSTableView.self, in: host).map { $0 as NSView }
                + views(NSCollectionView.self, in: host).map { $0 as NSView }
            let list = try #require(lists.first)
            let queue = try #require(list.enclosingScrollView)
            let before = queue.contentView.bounds.origin.y
            func wheel(_ delta: Int32, phase: CGScrollPhase) throws {
                let cg = try #require(CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1,
                                             wheel1: delta, wheel2: 0, wheel3: 0))
                cg.setIntegerValueField(.scrollWheelEventIsContinuous, value: 1)
                cg.setIntegerValueField(.scrollWheelEventScrollPhase, value: Int64(phase.rawValue))
                let event = try #require(NSEvent(cgEvent: cg))
                Fleet.lastScroll = .now
                queue.scrollWheel(with: event)
            }
            try wheel(0, phase: .began)
            for _ in 0..<4 {
                try wheel(-25, phase: .changed)
                drawSlice()
                try await Task.sleep(for: .milliseconds(16))
            }
            try wheel(0, phase: .ended)
            #expect(await eventually(within: 5) { abs(queue.contentView.bounds.origin.y - before) > 1 })
        }
    }

    private func drawSlice() {
        RunLoop.main.run(until: Date().addingTimeInterval(0.01))
    }

    private func views<T: NSView>(_ type: T.Type, in view: NSView) -> [T] {
        ((view as? T).map { [$0] } ?? []) + view.subviews.flatMap { views(type, in: $0) }
    }
}
#endif
