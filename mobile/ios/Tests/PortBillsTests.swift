import SwiftUI
import Testing
@testable import Groshi

struct PortBillsTests {
    @Test func invoiceWithoutNumberIsJustInvoice() {
        #expect(invoiceTitle("2026-038") == "Рахунок 2026-038")
        #expect(invoiceTitle(" ") == "Рахунок")
    }
}

/// Мить знімка з `demo.json`.
private let now: Int64 = 1_797_923_640

@MainActor
struct DebtsAndFopTests {
    /// За ключем рядок лишається розгорнутим: однакові ключі відкривали б двох людей разом.
    @Test func everyDebtorHasItsOwnKey() {
        for name in ["live", "edge", "long", "solo", "usd"] {
            let debts = demoLedger(name: name)!.debts(now: now)
            #expect(!debts.people.isEmpty)
            #expect(Set(debts.people.map(\.key)).count == debts.people.count)
            #expect(debts.people.allSatisfy { !$0.items.isEmpty })
        }
    }

    @Test func taxesOnlyWhenMacShowsThem() throws {
        #expect(demoLedger(name: "empty")!.fop(now: now) == nil)
        #expect(demoLedger(name: "solo")!.fop(now: now) == nil)
        let fop = try #require(demoLedger(name: "live")!.fop(now: now))
        #expect(fop.terms.count == 2 && fop.quarters.count == 4)
    }

    /// Розгорнуті борги не належать періоду «Огляду»: його зміна їх не згортає.
    @Test func openDebtorsOutliveThePeriod() {
        let periods = Periods()
        periods.openDebtors = ["оля 1"]
        periods.backOpen = true
        periods.home = .three
        #expect(periods.openDebtors == ["оля 1"] && periods.backOpen)
        #expect(BillsPart.allCases.map(\.title) == ["Проєкти", "Рахунки", "Борги"])
    }
}
