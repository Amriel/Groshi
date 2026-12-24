import CoreGraphics
import Testing
@testable import Groshi

@MainActor @Suite(.timeLimit(.minutes(1)))
struct PagerTests {
    private func pager(_ tab: Tab) -> Pager {
        let pager = Pager(tab)
        pager.width = 400
        return pager
    }

    @Test func neighboursEndAtTheEdges() {
        #expect(pager(.home).next(right: true) == nil)
        #expect(pager(.home).next(right: false) == .ops)
        #expect(pager(.pays).next(right: true) == .ops)
        #expect(pager(.advisor).next(right: false) == nil)
    }

    /// Сусід стоїть упритул із того боку, звідки заїде.
    @Test func neighbourFollowsTheFinger() {
        let pager = pager(.ops)
        pager.begin(right: false)
        pager.move(-100)
        #expect(pager.aside == .pays)
        #expect(pager.place(.ops) == -100 && pager.place(.pays) == 300)
        // Палець повернувся далі за початок: порожнечі з того боку не видно.
        pager.move(80)
        #expect(pager.place(.ops) == 0 && pager.place(.pays) == 400)
        pager.begin(right: true)
        pager.move(100)
        #expect(pager.aside == .home && pager.place(.home) == -300)
    }

    /// Без руху екрана: вирішує те саме правило, а анімації чекати не треба.
    @Test func shortPullStaysAndFlickTurns() {
        let pager = pager(.ops)
        pager.still = true
        func pull(_ x: CGFloat, _ speed: CGFloat) -> Tab {
            pager.pick(.ops)
            pager.begin(right: x > 0)
            pager.move(x)
            #expect(pager.shift == 0)
            pager.end(x, speed: speed)
            #expect(pager.aside == nil)
            return pager.tab
        }
        #expect(pull(-100, 0) == .ops)
        #expect(pull(-200, 0) == .pays)
        #expect(pull(-40, -400) == .pays)
        #expect(pull(200, 0) == .home)
        // Потягли далеко, але різко повернули назад.
        #expect(pull(-200, 1200) == .ops)
    }

    @Test func secondFlickStartsFromWhereTheFirstWasGoing() {
        let pager = pager(.home)
        pager.begin(right: false)
        pager.end(-300, speed: 0)
        // Анімація ще йде, а палець уже знову тягне.
        #expect(pager.lit == .ops && pager.next(right: false) == .pays)
        pager.begin(right: false)
        #expect(pager.tab == .ops && pager.aside == .pays && pager.shift == 0)
    }

    @Test func tappingTheBarDropsTheMove() {
        let pager = pager(.home)
        pager.begin(right: false)
        pager.end(-300, speed: 0)
        pager.pick(.bills)
        #expect(pager.tab == .bills && pager.aside == nil && pager.place(.bills) == 0)
    }
}
