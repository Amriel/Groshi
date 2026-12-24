import Testing
@testable import Groshi

/// Мить знімка з `demo.json`.
private let now: Int64 = 1_797_923_640

/// Число з «Показати всі 40 операцій».
private func offered(_ brief: Brief) -> Int? {
    brief.more.flatMap { Int($0.filter(\.isNumber)) }
}

@MainActor @Suite(.timeLimit(.minutes(1)))
struct DrillTests {
    @Test func showAllHasExactlyThatManyOperations() {
        let ledger = demoLedger(name: "long")!
        let drill = Drill()
        let shop = drill.merchants(ledger, .all)[0].name
        let sub = drill.category(ledger, .all, "Продукти").subs[0].name
        let asks: [(String?, String?, String?)] = [("Продукти", nil, nil), ("Продукти", sub, nil), (nil, nil, shop)]
        for (cat, sub, merchant) in asks {
            let brief = drill.brief(ledger, .all, now: now, cat: cat, sub: sub, merchant: merchant)
            let answer = OpsAnswer(ledger: ledger, now: now, filter: .all, query: "", cat: cat, sub: sub,
                                   merchant: merchant, counted: true)
            #expect(brief.rows.count == 25)
            #expect(answer.days.flatMap(\.rows).count == offered(brief))
        }
    }

    @Test func bridgeIsAskedOncePerCopyAndPeriod() {
        let ledger = demoLedger(name: "long")!
        let drill = Drill()
        let ask = { (ledger: Ledger, period: Period) in
            _ = drill.merchants(ledger, period)
            _ = drill.category(ledger, period, "Продукти")
            _ = drill.brief(ledger, period, now: now, cat: "Продукти")
        }
        ask(ledger, .all)
        ask(ledger, .all)
        #expect(drill.asked == 3)
        ask(ledger, .three)
        #expect(drill.asked == 6)
        // Інша валюта чи новий знімок — інший обʼєкт.
        ask(ledger.shownIn(code: "USD"), .three)
        #expect(drill.asked == 9)
    }

    @Test func periodChangeCollapsesAndNothingElseDoes() {
        let periods = Periods()
        periods.openCats = ["Кафе"]
        periods.openSubs = [SubKey(cat: "Кафе", sub: "")]
        periods.openShops = ["Метро"]
        periods.show(period: .three, cat: "Кафе")
        #expect(periods.openCats == ["Кафе"])
        #expect(periods.openShops == ["Метро"])
        periods.home = .three
        #expect(periods.openCats.isEmpty && periods.openSubs.isEmpty && periods.openShops.isEmpty)
    }

    @Test func otherPeriodDropsTheHiddenLimit() {
        let periods = Periods()
        periods.show(period: .three, cat: "Кафе", counted: true)
        periods.ops = .all
        #expect(!periods.counted)
        #expect(periods.cat == "Кафе")
    }

    /// Картка взята з копії, з якої взято рядок: нова копія її не підміняє.
    @Test func openCardKeepsItsCopy() async {
        let rig = await Rig.opened()
        let ledger = demoLedger(name: "live")!
        let periods = Periods()
        rig.model.presentOp(0, in: ledger, periods: periods, tab: .constant(.ops))
        #expect(rig.model.sheet?.id == "op0")
        rig.model.presentOp(9_999, in: ledger, periods: periods, tab: .constant(.ops))
        #expect(rig.model.sheet?.id == "op0")
        rig.model.lock()
        #expect(rig.model.sheet == nil)
    }
}
