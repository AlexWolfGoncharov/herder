import Foundation
import Herder
@testable import HerderKit
import Testing

/// A session catching up after a reconnect (P26.35): its view and its list row say so while its
/// machine lists events it has yet to get, and stop the moment it has them.
@MainActor struct CatchingUpTests {
    @Test func theOpenSessionCatchesUpWhileItsMachineListsEventsItLacks() throws {
        guard case .opened(let fleet) = Profile.open(at: temporaryProfile(), client: "test") else {
            throw CancellationError()
        }
        var script = Script("01A", host: "devbox")
        var devbox = machine("devbox", name: "devbox", sessions: ["01A"])
        devbox.sessions[0].headSeq = 2
        fleet.setMachinesForTesting([devbox])
        fleet.applyForTesting(SessionUpdate(events: [script.event(created()), script.event(.turnStarted(turnId: "t1"))],
                                            streaming: []), to: script.key)
        #expect(!fleet.catchingUp(script.key))

        // Back after a drop: the machine lists two events this device missed, on their way.
        devbox.sessions[0].headSeq = 4
        fleet.setMachinesForTesting([devbox])
        #expect(fleet.catchingUp(script.key))
        fleet.applyForTesting(SessionUpdate(events: [script.event(.turnCompleted(turnId: "t1", usage: nil))],
                                            streaming: []), to: script.key)
        #expect(fleet.catchingUp(script.key))
        fleet.applyForTesting(SessionUpdate(events: [script.event(.titleChanged(title: "Done", source: .auto))],
                                            streaming: []), to: script.key)
        #expect(!fleet.catchingUp(script.key))
    }

    @Test func aRowCatchesUpOnlyOnceLoadedAndUntilItHasItsMachinesHead() {
        var script = Script("01A", host: "devbox")
        var devbox = machine("devbox", name: "devbox", sessions: ["01A"])
        func row(_ model: SessionModel?) -> SessionSummary? {
            let sessions = model.map { [script.key: $0] } ?? [:]
            return Lists(machines: [devbox], sessions: sessions).projects.lazy.flatMap(\.sessions)
                .first { $0.key == script.key }
        }
        devbox.sessions[0].headSeq = 3
        // Nothing of it here yet: the row shows what the machine lists, and nothing of a catch-up.
        #expect(row(nil)?.catchingUp == false)
        let behind = script.model([created(), .turnStarted(turnId: "t1")])
        #expect(row(behind)?.catchingUp == true)
        var current = behind
        current.apply(SessionUpdate(events: [script.event(.turnCompleted(turnId: "t1", usage: nil))], streaming: []))
        #expect(row(current)?.catchingUp == false)
    }
}
