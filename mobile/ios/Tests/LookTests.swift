import Foundation
import SwiftUI
import Testing
@testable import Groshi

/// Змінні `--назва:значення` одного блоку стилів прототипу.
private func tokens(after selector: String, in css: String) throws -> [String: Shade] {
    let start = try #require(css.range(of: selector)).upperBound
    let end = try #require(css.range(of: "}", range: start..<css.endIndex)).lowerBound
    var found: [String: Shade] = [:]
    for line in css[start..<end].split(separator: ";") {
        let pair = line.trimmingCharacters(in: .whitespacesAndNewlines).split(separator: ":", maxSplits: 1)
        guard pair.count == 2, pair[0].hasPrefix("--") else { continue }
        if let shade = shade(String(pair[1])) { found[String(pair[0].dropFirst(2))] = shade }
    }
    return found
}

private func shade(_ value: String) -> Shade? {
    if value.hasPrefix("#") {
        var hex = String(value.dropFirst())
        if hex.count == 3 { hex = hex.map { "\($0)\($0)" }.joined() }
        return UInt32(hex, radix: 16).map { Shade(rgb: $0) }
    }
    guard value.hasPrefix("rgba(") else { return nil }
    let parts = value.dropFirst(5).dropLast().split(separator: ",").compactMap { Double($0) }
    guard parts.count == 4 else { return nil }
    let rgb = UInt32(parts[0]) << 16 | UInt32(parts[1]) << 8 | UInt32(parts[2])
    return Shade(rgb: rgb, alpha: parts[3])
}

struct LookTests {
    @Test func themeMatchesPrototype() throws {
        let file = URL(fileURLWithPath: #filePath)
            .appending(path: "../../../../docs/superpowers/specs/2026-12-22-mobile-prototype.html")
            .standardized
        let css = try String(contentsOf: file, encoding: .utf8)
        let dark = try tokens(after: ":root{color-scheme:dark;", in: css)
        let light = dark.merging(try tokens(after: ":root[data-theme=light]{", in: css)) { _, new in new }
        for token in Token.allCases where token != .knob {
            #expect(Theme.shade(token, dark: true) == dark[token.rawValue], "темна \(token.rawValue)")
            #expect(Theme.shade(token, dark: false) == light[token.rawValue], "світла \(token.rawValue)")
        }
        // Усе кольорове з прототипу, крім його сцени, має свій токен.
        let extra = Set(dark.keys).subtracting(Token.allCases.map(\.rawValue))
        #expect(extra == ["stage", "frame"])
    }

    @Test func everySlotHasColour() {
        let tokens = (1...9).map { Theme.slotToken(UInt8($0)) }
        #expect(!tokens.contains(.textMute))
        #expect(Set(tokens).count == 9)
        #expect(Theme.slotToken(0) == .textMute)
        #expect(Theme.slotToken(10) == .textMute)
    }

    @Test func assetsHoldEveryIcon() {
        for name in Tab.allCases.map(\.icon) + ["i-eye", "i-gear", "i-lock"] {
            #expect(UIImage(named: name) != nil, "\(name)")
        }
    }
}

@MainActor @Suite(.timeLimit(.minutes(1)))
struct PreferenceTests {
    @Test func sheetGoesAwayWithLock() async {
        let rig = await Rig.opened()
        rig.model.presentSettings()
        #expect(rig.model.sheet != nil)
        rig.model.lock()
        #expect(rig.model.sheet == nil)
        #expect(rig.model.ledger == nil)
        #expect(rig.model.fetchMs == nil)
    }

    @Test func sheetGoesAwayWithWipe() async {
        let rig = await Rig.opened()
        rig.model.presentSettings()
        rig.model.wipe()
        #expect(rig.model.sheet == nil)
        await rig.model.wiping?.value
    }

    @Test func themeChoiceSurvivesRelaunch() {
        let rig = Rig()
        #expect(rig.model.theme == .system)
        rig.model.theme = .light
        #expect(rig.relaunched().theme == .light)
    }

    @Test func currencyWalksInACircle() async {
        let rig = await Rig.opened()
        #expect(rig.model.currency == "")
        var seen: [String] = []
        for _ in 0..<3 {
            rig.model.nextCurrency()
            #expect(rig.model.ledger?.shown() == rig.model.currency)
            seen.append(rig.model.currency)
        }
        #expect(seen == ["USD", "EUR", "UAH"])
    }

    @Test func currencySurvivesRelaunchAndFreshData() async {
        let rig = await Rig.opened()
        rig.model.nextCurrency()
        await rig.model.refresh()
        #expect(rig.model.ledger?.shown() == "USD")
        #expect(rig.model.ledger?.home(now: rig.model.now).capital.text.hasSuffix("$") == true)

        let again = rig.relaunched()
        #expect(again.currency == "USD")
        // Копія, а далі свіже — обидві вже в доларах.
        let gate = Gate()
        rig.phone.fetchGate = gate
        let start = Task { await again.activated() }
        await rig.log.wait("phone.fetch")
        while again.ledger == nil { await Task.yield() }
        #expect(again.ledger?.shown() == "USD")
        gate.open()
        await start.value
        #expect(again.ledger?.shown() == "USD")
    }

    @Test func withoutChoiceNextCurrencyDoesNothing() async {
        let rig = Rig()
        rig.phone.fresh = demoLedger(name: "solo")!
        await rig.model.activated()
        let before = rig.model.ledger
        rig.model.nextCurrency()
        #expect(rig.model.currency == "")
        #expect(rig.model.ledger === before)
        // Замкнена апка теж не падає.
        rig.model.lock()
        rig.model.nextCurrency()
        #expect(rig.model.currency == "")
    }

    @Test func wipeKeepsCurrencyLikeTheme() async {
        let rig = await Rig.opened()
        rig.model.nextCurrency()
        rig.model.wipe()
        await rig.model.wiping?.value
        #expect(rig.relaunched().currency == "USD")
    }

    @Test func hideAtLaunchHidesFromTheFirstFrame() async {
        let rig = Rig()
        rig.model.hideAtLaunch = true
        #expect(rig.relaunched().hideSums)

        await rig.model.activated()
        rig.model.lock(manual: true)
        rig.model.hideSums = false
        // Сповіщення приходить ще ДО зміни стану: суми на цю мить уже мають бути сховані.
        let seen = Flag()
        withObservationTracking { _ = rig.model.stage } onChange: {
            MainActor.assumeIsolated { seen.hidden = rig.model.hideSums }
        }
        await rig.model.unlock()
        #expect(rig.model.stage == .open)
        #expect(seen.hidden == true)
    }

}

@MainActor
private final class Flag {
    var hidden: Bool?
}
