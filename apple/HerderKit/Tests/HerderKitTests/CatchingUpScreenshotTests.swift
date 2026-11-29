#if os(macOS)
import AppKit
import Foundation
import Herder
@testable import HerderKit
import SwiftUI
import Testing

/// Draws sessions catching up after a reconnect (P26.35): on the Mac, the list pane, where two
/// rows still catching up have a spinner by their age, beside the open one, whose header says
/// "Catching up…"; and that session at an iPhone's width. Attaches each; with
/// `HERDER_SCREENSHOT_DIR` set, also writes them there as `catching-up-mac.png` and
/// `catching-up-iphone.png`.
@MainActor @Suite(.serialized) struct CatchingUpScreenshotTests {
    static let ids = (0..<8).map { String(format: "01K%023d", $0) }
    static let key = SessionKey(hostId: "studio", sessionId: ids[0])

    @Test func drawsTheListPaneBesideASessionCatchingUp() async throws {
        let (fleet, project) = try await sampleFleet()
        let view = DesktopShell(fleet: fleet, sheet: .constant(nil), item: .constant(.project(project)),
                                pages: .constant(PageStack()), session: .constant(Self.key), draft: .constant(nil),
                                people: FleetPeople(fleet: fleet), opened: { _ in }, perform: { _ in })
        try await shoot(view, size: CGSize(width: 1100, height: 520), named: "catching-up-mac.png")
    }

    @Test func drawsTheSessionCatchingUpAtTheIPhonesWidth() async throws {
        let (fleet, _) = try await sampleFleet()
        try await shoot(SessionView(fleet: fleet, key: Self.key), size: CGSize(width: 390, height: 520),
                        named: "catching-up-iphone.png")
    }

    /// A machine back after a drop, listing a project's sessions: the first and the third have
    /// events on their way, the rest are current.
    private func sampleFleet() async throws -> (Fleet, String) {
        guard case .opened(let fleet) = Profile.open(at: temporaryProfile(), client: "test") else {
            throw CancellationError()
        }
        let api = "github.com/acme/api"
        var studio = machine("studio", name: "studio", sessions: Self.ids, projects: [
            Project(projectId: api, name: "api", paths: [], defaultPermissionMode: nil, defaultAccount: nil, setupCommand: nil),
        ])
        studio.address = "studio.tail1234.ts.net:7447"
        var updates: [(SessionKey, [Event])] = []
        for (index, id) in Self.ids.enumerated() {
            var script = Script(id, host: "studio")
            let title = index == 0 ? "Run checkout e2e in more browsers" : "Task \(index)"
            let events = [
                script.event(created(branch: "herder/\(index)")),
                script.event(.titleChanged(title: title, source: .auto)),
                script.event(.turnStarted(turnId: "t1")),
                script.event(.itemAdded(item: Item(agentMessage: nil, parentCallId: nil, id: "u1", turnId: "t1",
                                                   body: .userMessage(text: "Run the checkout e2e suite in Safari.", attachments: [])))),
                script.event(.itemAdded(item: Item(agentMessage: nil, parentCallId: nil, id: "a1", turnId: "t1",
                                                   body: .assistantMessage(text: "All 42 checkout tests pass in Safari.")))),
                script.event(.turnCompleted(turnId: "t1", usage: nil)),
            ]
            studio.sessions[index].projectId = api
            studio.sessions[index].headSeq = UInt64(events.count) + (index == 0 || index == 2 ? 40 : 0)
            updates.append((script.key, events))
        }
        fleet.setMachinesForTesting([studio])
        for (key, events) in updates {
            fleet.applyForTesting(SessionUpdate(events: events, streaming: []), to: key)
        }
        // The lists rebuild a moment after the sessions change.
        try await Task.sleep(for: .milliseconds(300))
        let project = try #require(fleet.lists.projects.first { $0.projectId == api }).id
        return (fleet, project)
    }

    private func shoot(_ content: some View, size: CGSize, named name: String) async throws {
        let view = content
            .frame(width: size.width, height: size.height, alignment: .top)
            .background(Theme.canvas)
            .environment(\.colorScheme, .dark)
        let host = NSHostingView(rootView: view)
        host.appearance = NSAppearance(named: .darkAqua)
        host.frame = NSRect(origin: .zero, size: size)
        let window = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        window.contentView = host
        // Past `CatchingUpMark.delay` from when the list's rows appear, a moment after the
        // header, after which the marks show.
        for _ in 0..<30 {
            host.layoutSubtreeIfNeeded()
            try await Task.sleep(for: .milliseconds(100))
        }
        let rep = try #require(host.bitmapImageRepForCachingDisplay(in: host.bounds))
        host.cacheDisplay(in: host.bounds, to: rep)
        let png = try #require(rep.representation(using: .png, properties: [:]))
        Attachment.record(png, named: name)
        if let dir = ProcessInfo.processInfo.environment["HERDER_SCREENSHOT_DIR"] {
            try png.write(to: URL(fileURLWithPath: dir).appendingPathComponent(name))
        }
    }
}
#endif
