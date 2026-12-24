import Testing
@testable import Groshi

/// Мить знімка з `demo.json`.
private let now: Int64 = 1_797_923_640

@MainActor @Suite(.timeLimit(.minutes(1)))
struct PeriodTests {
    @Test func twoTapsMakeARange() {
        var pick = PeriodPick()
        #expect(pick.bounds == nil)
        pick.tap("2026-11-03")
        #expect(pick.bounds! == ("2026-11-03", "2026-11-03"))
        pick.tap("2026-11-17")
        #expect(pick.bounds! == ("2026-11-03", "2026-11-17"))
        #expect(pick.contains("2026-11-10"))
        #expect(!pick.contains("2026-11-18"))
        // Третій дотик починає заново.
        pick.tap("2026-12-01")
        #expect(pick.bounds! == ("2026-12-01", "2026-12-01"))
    }

    @Test func earlierSecondTapSwapsEnds() {
        var pick = PeriodPick()
        pick.tap("2026-11-17")
        pick.tap("2026-11-03")
        #expect(pick.bounds! == ("2026-11-03", "2026-11-17"))
    }

    @Test func wholeMonthIsAPeriodOfTheBridge() {
        let ledger = demoLedger(name: "long")!
        let month = ledger.calendar(ym: "2026-11", now: now)
        let bounds = ledger.periodBounds(now: now, period: .month(ym: month.ym))!
        #expect(bounds.from == "2026-11-01")
        #expect(bounds.to == "2026-11-30")
        #expect(ledger.periodCard(now: now, period: .month(ym: month.ym)).title == "Листопад")
    }

    /// Кнопки «Огляду»: свій період і чужий місяць не підсвічують не ту.
    @Test func buttonsMatchThePeriods() {
        for preset in PeriodPreset.allCases {
            if let period = preset.period { #expect(PeriodPreset(period) == preset) }
        }
        #expect(PeriodPreset(.month(ym: "2026-08")) == .month && PeriodPreset.month.period == nil)
        #expect(PeriodPreset(.custom(from: "2026-11-01", to: "2026-11-03")) == .custom)
    }

    @Test func categoryOpensOperationsOfTheSamePeriod() {
        let periods = Periods()
        periods.home = .three
        #expect(periods.ops == .all)
        periods.show(period: .three, cat: "Кафе", counted: true)
        #expect(periods.ops == .three)
        #expect(periods.cat == "Кафе")
        // «Огляд» лишається при своєму.
        #expect(periods.home == .three)

        let ledger = demoLedger(name: "long")!
        let answer = OpsAnswer(ledger: ledger, now: now, filter: .all, query: "", period: periods.ops,
                               cat: periods.cat)
        let rows = answer.days.flatMap(\.rows)
        #expect(!rows.isEmpty)
        #expect(rows.allSatisfy { $0.cat == "Кафе" })
    }

    @Test func droppingTheChipKeepsThePeriod() {
        let periods = Periods()
        periods.show(period: .month(ym: "2026-12"), cat: "Кафе", sub: "Разове", counted: true)
        periods.dropCat()
        #expect(periods.sub == nil)
        #expect(!periods.counted)
        #expect(periods.ops == .month(ym: "2026-12"))
        #expect(periods.cat == nil)
    }

    @Test func emptyPeriodOffersAllTime() {
        let ledger = demoLedger(name: "live")!
        let none = OpsAnswer(ledger: ledger, now: now, filter: .all, query: "", period: .month(ym: "2020-01"))
        #expect(OpsAnswer.emptyText(none) == "За цей період нічого немає")
        #expect(none.offersAll)
        #expect(!OpsAnswer(ledger: ledger, now: now, filter: .all, query: "немаєтакого").offersAll)
    }
}
