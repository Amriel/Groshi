import Testing
@testable import Groshi

/// Мить знімка з `demo.json`.
private let now: Int64 = 1_797_923_640

@MainActor @Suite(.timeLimit(.minutes(1)))
struct OrderTests {
    @Test func newestFirstByDefault() {
        let periods = Periods()
        #expect(periods.sort == .date)
        #expect(!periods.ascending)
        #expect(periods.plainOrder)
    }

    /// Як на Mac: дати й суми — зі старших, назви — за абеткою.
    @Test func everyFieldStartsFromItsNaturalEnd() {
        let periods = Periods()
        periods.choose(.merchant)
        #expect(periods.ascending && !periods.plainOrder)
        periods.choose(.category)
        #expect(periods.ascending)
        periods.choose(.amount)
        #expect(!periods.ascending && !periods.plainOrder)
        // Той самий пункт ще раз не скидає вибраний напрямок.
        periods.ascending = true
        periods.choose(.amount)
        #expect(periods.ascending)
        periods.choose(.date)
        #expect(periods.plainOrder)
    }

    @Test func orderOutlivesPeriodAndCardJumps() {
        let periods = Periods()
        periods.choose(.amount)
        periods.ops = .three
        periods.show(period: .all, cat: "Кафе")
        #expect(periods.sort == .amount)
    }

    /// Не за датою міст віддає один блок без назви: заголовка дня немає.
    @Test func otherOrderIsOneUntitledBlock() {
        let ledger = demoLedger(name: "long")!
        let byDate = OpsAnswer(ledger: ledger, now: now, filter: .all, query: "")
        let bySum = OpsAnswer(ledger: ledger, now: now, filter: .all, query: "", sort: .amount)
        #expect(byDate.flat == nil)
        #expect(bySum.days.count == 1)
        #expect(bySum.flat?.count == byDate.days.reduce(0) { $0 + $1.rows.count })
    }

    /// Поточний місяць — це `nil`: він сам рухається з новими даними.
    @Test func pickedCurrentMonthFollowsTheSnapshot() {
        let periods = Periods()
        periods.pickMonth("2026-11", current: "2026-12")
        #expect(periods.home == .month(ym: "2026-11"))
        periods.pickMonth("2026-12", current: "2026-12")
        #expect(periods.home == nil)
    }

    /// Мерчант лишається, а підкатегорія й «лише пораховане» належали старій категорії.
    @Test func pickedCategoryKeepsTheRestOfTheFilter() {
        let periods = Periods()
        periods.show(period: .three, cat: "Кафе", sub: "Обід", merchant: "Глечик", counted: true)
        let jump = periods.jump
        periods.pickCat("Продукти")
        #expect(periods.cat == "Продукти" && periods.sub == nil && !periods.counted)
        #expect(periods.merchant == "Глечик" && periods.ops == .three && periods.jump == jump)
    }

    @Test func categorySheetOffersEveryCategoryOnce() {
        let cats = demoLedger(name: "long")!.opCats().map(\.name)
        #expect(cats.count > 3 && Set(cats).count == cats.count)
        #expect(demoLedger(name: "empty")!.opCats().isEmpty)
    }

    @Test func tabsAreNamedAsOnMac() {
        #expect(Tab.allCases.map(\.title) == ["Огляд", "Операції", "Підписки", "Інвестиції", "Кошториси", "Порадник"])
    }

    @Test func accountsSheetLeavesWithLock() async {
        let rig = await Rig.opened()
        rig.model.presentAccounts(in: demoLedger(name: "live")!)
        #expect(rig.model.sheet?.id == "accounts")
        rig.model.lock()
        #expect(rig.model.sheet == nil)
    }

    @Test func hiddenChartSpeaksNoNumbers() {
        let bars = demoLedger(name: "live")!.monthBars()
        #expect(!bars.isEmpty)
        #expect(bars.allSatisfy { !$0.spoken.hidden.contains("витрати") })
    }
}
