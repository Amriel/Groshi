import Testing
@testable import Groshi

/// Мить знімка з `demo.json`.
private let now: Int64 = 1_797_923_640

@MainActor @Suite(.timeLimit(.minutes(1)))
struct SubsTests {
    private func row(_ ledger: Ledger, _ title: String) -> RegularRow? {
        let subs = ledger.regulars(now: now)
        return (subs.active + subs.stopped + subs.finds + subs.off).first { $0.title == title }
    }

    /// Скільки обіцяє кнопка картки, стільки й покажуть «Операції».
    @Test func buttonPromisesExactlyWhatOperationsShow() throws {
        let ledger = demoLedger(name: "live")!
        for title in ["Хмарне сховище", "Музика, сімейна", "Супермаркет «Лан»"] {
            let row = try #require(row(ledger, title))
            let card = try #require(ledger.regularCard(now: now, key: row.key))
            let answer = OpsAnswer(ledger: ledger, now: now, filter: .all, query: "", regular: row.key)
            #expect(answer.days.flatMap(\.rows).count == card.ops.flatMap { Int($0.filter(\.isNumber)) })
        }
    }

    @Test func jumpReplacesEveryEarlierLimit() {
        let periods = Periods()
        periods.show(period: .three, cat: "Кафе", sub: "Кава", merchant: "Метро", counted: true)
        let jump = periods.jump
        let key = RegularKey(key: "a1", name: "Оренда")
        periods.show(period: .all, regular: key)
        #expect(periods.regular == key && periods.ops == .all && periods.jump == jump + 1)
        #expect(periods.cat == nil && periods.sub == nil && periods.merchant == nil && !periods.counted)
        // І навпаки: перехід за мерчантом не лишає підписку, якої на екрані вже не видно.
        periods.show(period: .all, merchant: "Метро")
        #expect(periods.regular == nil)
    }

    @Test func calendarStaysOnTheCurrentMonthUntilTurned() {
        let ledger = demoLedger(name: "live")!
        let periods = Periods()
        let january = now + 12 * 86_400
        #expect(ledger.payMonth(now: now, ym: periods.payMonth).ym == "2026-12")
        #expect(ledger.payMonth(now: january, ym: periods.payMonth).ym == "2027-01")
        periods.payMonth = "2026-11"
        let shown = ledger.payMonth(now: january, ym: periods.payMonth)
        #expect(shown.ym == "2026-11" && !shown.current)
    }

    /// Повна дорога: команда, відповідь, новий знімок, скасування.
    @Test func switchedOffReturnsAndCanBeUndone() async throws {
        let rig = Rig()
        rig.phone.mac = demoPhone(name: "ok")
        await rig.model.activated()
        let desk = try #require(rig.model.desk)
        for (title, next) in [("Кіно вдома", nil), ("Старий хостинг", "2027-01-15"), ("Журнал «Поле»", "2027-01-20")] {
            let ledger = try #require(rig.model.ledger)
            let key = try #require(row(ledger, title)).key
            let back = try #require(ledger.regularCard(now: now, key: key)?.restore)
            #expect(back.asks == (next != nil) && back.why == nil)
            rig.model.presentRegular(key, in: ledger, periods: Periods(), tab: .constant(.pays))
            await desk.send(.restore(key)) { try $0.prepareRestore(ledger: ledger, key: key, next: next, now: now) }
            #expect(desk.notice == Desk.Notice(text: Phrase(text: "Підписку відновлено", hidden: "Підписку відновлено"), good: true))
            #expect(rig.model.sheet?.id == "sub-\(key)")
            let fresh = try #require(rig.model.ledger)
            #expect(fresh.regularCard(now: now, key: key)?.restore == nil)
            #expect(fresh.regulars(now: now).active.contains { $0.key == key })
        }
        let ledger = try #require(rig.model.ledger)
        #expect(ledger.regulars(now: now).off.isEmpty)
        #expect(desk.undo(ledger)?.place == .subscriptions)
        await desk.send(.undo) { try $0.prepareUndo(ledger: ledger) }
        #expect(try #require(rig.model.ledger).regulars(now: now).stopped.map(\.title) == ["Журнал «Поле»"])
    }

    @Test func ownSwitchesOffAndCanReturn() async throws {
        let rig = Rig()
        rig.phone.mac = demoPhone(name: "ok")
        await rig.model.activated()
        let desk = try #require(rig.model.desk)
        for title in ["Оренда", "Журнал «Поле»"] {
            let ledger = try #require(rig.model.ledger)
            let key = try #require(row(ledger, title)).key
            #expect(ledger.regularCard(now: now, key: key)?.canOff == true)
            rig.model.presentRegular(key, in: ledger, periods: Periods(), tab: .constant(.pays))
            await desk.send(.switchOff(key)) { try $0.prepareSwitchOff(ledger: ledger, key: key) }
            #expect(desk.notice?.text.text == "Підписку вимкнено" && desk.notice?.good == true)
            // Картка лишається відкритою й уже пропонує зворотне.
            #expect(desk.last == .switchOff(key) && rig.model.sheet?.id == "sub-\(key)")
            let fresh = try #require(rig.model.ledger)
            let card = try #require(fresh.regularCard(now: now, key: key))
            #expect(!card.canOff && card.restore?.asks == (title != "Оренда"))
            #expect(fresh.regulars(now: now).off.contains { $0.key == key })
        }
        let ledger = try #require(rig.model.ledger)
        #expect(desk.undo(ledger)?.place == .subscriptions)
        await desk.send(.undo) { try $0.prepareUndo(ledger: ledger) }
        #expect(try #require(rig.model.ledger).regulars(now: now).stopped.map(\.title) == ["Журнал «Поле»"])
    }

    @Test func switchOnTheMacDecidesWhetherToOffer() async throws {
        let rig = Rig()
        rig.phone.mac = demoPhone(name: "locked")
        await rig.model.activated()
        let ledger = try #require(rig.model.ledger)
        let key = try #require(row(ledger, "Кіно вдома")).key
        #expect(ledger.regularCard(now: now, key: key)?.restore?.why?.contains("Налаштування") == true)
        let desk = try #require(rig.model.desk)
        #expect(await desk.send(.restore(key)) { try $0.prepareRestore(ledger: ledger, key: key, next: nil, now: now) } == nil)
        #expect(desk.notice?.good == false)
        let own = try #require(row(ledger, "Оренда")).key
        #expect(ledger.regularCard(now: now, key: own)?.canOff == false)
    }

    @Test func sheetOpensOnlyForAKnownSubscription() async throws {
        let rig = await Rig.opened()
        let ledger = demoLedger(name: "live")!
        let periods = Periods()
        rig.model.presentRegular("немає", in: ledger, periods: periods, tab: .constant(.pays))
        #expect(rig.model.sheet == nil)
        let key = try #require(row(ledger, "Оренда")).key
        rig.model.presentRegular(key, in: ledger, periods: periods, tab: .constant(.pays))
        #expect(rig.model.sheet?.id == "sub-\(key)")
        rig.model.lock()
        #expect(rig.model.sheet == nil)
    }
}
