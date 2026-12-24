import Foundation
import SwiftUI
import Testing
@testable import Groshi

@MainActor @Suite(.timeLimit(.minutes(1)))
struct OpsTests {
    @Test func lateAnswerIsDropped() async {
        let log = CallLog()
        let gate = Gate()
        let latest = Latest<Int>()
        latest.ask {
            log.add("slow")
            gate.pass()
            return 1
        }
        let slow = latest.task
        await log.wait("slow")
        latest.ask { 2 }
        await latest.task?.value
        #expect(latest.value == 2)
        gate.open()
        await slow?.value
        #expect(latest.value == 2)
    }

    @Test func typingWaitsAndOnlyLastQueryIsComputed() async {
        let log = CallLog()
        let latest = Latest<Int>()
        latest.ask(pause: .seconds(30)) {
            log.add("first")
            return 1
        }
        let first = latest.task
        latest.ask(pause: .milliseconds(10)) { 2 }
        await latest.task?.value
        await first?.value
        #expect(latest.value == 2)
        #expect(!log.has("first"))
    }

    @Test func firstAnswerIsNotEmptyState() async {
        let latest = Latest<OpsAnswer>()
        #expect(OpsAnswer.emptyText(latest.value) == nil)
        let ledger = demoLedger(name: "empty")!
        latest.ask { OpsAnswer(ledger: ledger, now: 1_797_923_640, filter: .all, query: "") }
        #expect(OpsAnswer.emptyText(latest.value) == nil)
        await latest.task?.value
        #expect(OpsAnswer.emptyText(latest.value) == "Операцій ще немає")

        let live = demoLedger(name: "live")!
        let none = OpsAnswer(ledger: live, now: 1_797_923_640, filter: .all, query: "немаєтакого")
        #expect(OpsAnswer.emptyText(none) == "Нічого не знайдено. Спробуйте іншу назву або суму.")
        #expect(OpsAnswer.emptyText(OpsAnswer(ledger: live, now: 1_797_923_640, filter: .all, query: "")) == nil)
    }

    @Test func dayStepChangesAtMacMidnight() {
        // Північ у поясі +05:45 — 18:15 UTC: кратне чверті години, як у будь-якому поясі.
        let midnight: Int64 = 1_797_897_600 - (5 * 3600 + 45 * 60)
        #expect(opsStep(midnight - 1) != opsStep(midnight))
        #expect(opsStep(midnight) == opsStep(midnight + 60))
    }

    /// Пошук живе лише в `@State` екрана, а той замикання прибирає разом з даними.
    @Test func queryLeavesWithLock() async {
        let rig = await Rig.opened()
        rig.model.present("op") { EmptyView() }
        rig.model.lock()
        #expect(rig.model.sheet == nil)
        #expect(rig.model.ledger == nil)
        #expect(!Mirror(reflecting: rig.model).children.contains { ($0.label ?? "").contains("query") })
    }

    @Test func bigHistoryIsFast() {
        let ledger = demoLedger(name: "long")!
        let clock = ContinuousClock()
        var answer: OpsAnswer?
        let all = clock.measure { answer = OpsAnswer(ledger: ledger, now: 1_797_923_640, filter: .all, query: "") }
        let lan = OpsQuery(filter: .all, query: "лан", period: .all, cat: nil, sub: nil, merchant: nil,
                           regular: nil, counted: false, sort: .date, ascending: false)
        let found = clock.measure { _ = ledger.ops(now: 1_797_923_640, query: lan) }
        let days = answer!.days
        let rows = days.reduce(0) { $0 + $1.rows.count }
        #expect(rows > 3500)
        #expect(Set(days.map(\.key)).count == days.count)
        #expect(all < .seconds(1))
        #expect(found < .seconds(1))
    }
}
