import Foundation
import Testing
@testable import Groshi

/// Мить знімка з `demo.json`.
private let now: Int64 = 1_797_923_640

@MainActor @Suite(.timeLimit(.minutes(1)))
struct PortTests {
    @Test func fingerFindsTheNearestDay() {
        #expect(Scrub.index(at: 0, width: 300, count: 4) == 0)
        #expect(Scrub.index(at: 49, width: 300, count: 4) == 0)
        #expect(Scrub.index(at: 51, width: 300, count: 4) == 1)
        #expect(Scrub.index(at: 300, width: 300, count: 4) == 3)
        // Палець зʼїхав за край графіка, а не зник.
        #expect(Scrub.index(at: -40, width: 300, count: 4) == 0)
        #expect(Scrub.index(at: 900, width: 300, count: 4) == 3)
        // Ширини ще немає або точка одна.
        #expect(Scrub.index(at: 10, width: 0, count: 4) == 0)
        #expect(Scrub.index(at: 10, width: 300, count: 1) == 0)
    }

    /// Рядок, що обіцяє картку, мусить її мати, а графік — підпис до кожної точки.
    @Test func everyRowAndPointLeadsSomewhere() throws {
        for name in ["live", "edge", "long", "usd"] {
            let ledger = demoLedger(name: name)!
            let port = ledger.port(now: now)
            let rows = [port.papers, port.coins].compactMap(\.self).flatMap(\.groups).flatMap(\.rows)
            #expect(!rows.isEmpty)
            for row in rows where row.opens {
                let asset = try #require(ledger.asset(now: now, key: row.key))
                #expect(asset.symbol == row.symbol)
                for span in asset.spans { check(ledger, .price(key: row.key, span: span.span)) }
            }
            for window in port.windows {
                // Цін за день Mac міг іще не мати: замість лінії екран пояснює, чому її немає.
                if name == "edge", window.window == .day {
                    let moves = try #require(ledger.portMoves(now: now, window: .day))
                    #expect(ledger.curve(now: now, of: .papers(window: .day, profit: true)) == nil)
                    #expect(moves.tiles.isEmpty && !moves.note.text.isEmpty)
                    continue
                }
                check(ledger, .papers(window: window.window, profit: true))
                check(ledger, .papers(window: window.window, profit: false))
            }
            check(ledger, .coins)
            check(ledger, .goal)
        }
    }

    private func check(_ ledger: Ledger, _ of: CurveOf) {
        guard let curve = ledger.curve(now: now, of: of) else {
            Issue.record("немає лінії \(of)")
            return
        }
        #expect(curve.dots.count > 1)
        #expect(curve.dots.allSatisfy { (0...1).contains($0.x) && (0...1).contains($0.y) })
        #expect(curve.marks.allSatisfy { curve.dots.indices.contains(Int($0.at)) && (0...1).contains($0.y) })
        for at in curve.dots.indices { #expect(ledger.curvePoint(now: now, of: of, at: UInt32(at)) != nil) }
        #expect(ledger.curvePoint(now: now, of: of, at: UInt32(curve.dots.count)) == nil)
    }

    /// VoiceOver палець на лінії не тримає: він міняє день рухом угору чи вниз і чує суму.
    @Test func voiceStepsThroughTheLine() throws {
        let ledger = demoLedger(name: "live")!
        let papers = CurveOf.papers(window: .all, profit: true)
        let last = try #require(ledger.curve(now: now, of: papers)).dots.count - 1
        let end = try #require(ledger.curvePoint(now: now, of: papers, at: UInt32(last)))
        #expect(end.spoken(hidden: false).hasPrefix("21 грудня, плюс 176"))
        #expect(end.spoken(hidden: true) == "21 грудня, " + hiddenSpoken())
        // Ціна паперу — не моя сума: око її не ховає.
        let price = try #require(ledger.curvePoint(now: now, of: .price(key: "3:KO", span: .year), at: 0))
        #expect(price.spoken(hidden: true) == price.spoken(hidden: false))
        let nb = "\u{00A0}"
        #expect(PhraseText.spoken("•••• × 71,59\(nb)$") == hiddenSpoken() + " × 71,59\(nb)$")
        #expect(PhraseText.spoken("з ••••\(nb)₴, далі") == "з " + hiddenSpoken() + ", далі")
        #expect(PhraseText.spoken("ціль 45\(nb)%, −2,3") == "ціль 45\(nb)%, мінус 2,3")

        #expect(CurveView.step(from: nil, last: 100, forward: false) == 90)
        #expect(CurveView.step(from: 95, last: 100, forward: true) == 100)
        #expect(CurveView.step(from: 4, last: 100, forward: false) == 0)
        // Коротка лінія: крок не може бути нульовим.
        #expect(CurveView.step(from: 1, last: 3, forward: true) == 2)
    }

    @Test func oldCopyIsAPlainList() throws {
        let port = demoLedger(name: "solo")!.port(now: now)
        #expect(port.papers == nil && port.coins == nil && port.links.isEmpty)
        let whole = try #require(port.whole)
        #expect(whole.groups.flatMap(\.rows).allSatisfy { !$0.opens })
    }

    /// Сторінка позиції переживає замок, як і кошторис.
    @Test func pageComesBackAfterTheLock() async {
        let rig = await Rig.opened()
        rig.model.open(.asset("0:VWCE"))
        rig.model.closePage()
        #expect(rig.model.page == nil)
        rig.model.open(.port(.taxes))
        rig.model.lock()
        #expect(rig.model.page == nil)
        await rig.model.unlock()
        #expect(rig.model.page == .port(.taxes))
    }

    @Test func launchArgumentsNameEveryPage() {
        let pages: [(String, PortPage)] = [
            ("divs", .divs), ("split", .split), ("goal", .goal), ("taxes", .taxes), ("watch", .watch),
        ]
        for (name, page) in pages { #expect(Demo.page("port:\(name)") == .port(page)) }
        #expect(Demo.page("port:немає") == nil)
        // У ключі позиції є двокрапка.
        #expect(Demo.page("asset:3:KO") == .asset("3:KO"))
    }
}
