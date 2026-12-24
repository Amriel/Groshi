import Foundation
import Testing
@testable import Groshi

/// Рахунок: виставлення, оплата й файл — справжнім мостом, із фальшивим Mac у памʼяті.
@MainActor @Suite(.timeLimit(.minutes(1)))
struct InvoiceTests {
    /// Проєкт без неоплаченого й без запису клієнта.
    private let free = "p1797000000030"

    private func opened(_ mac: String = "ok") async throws -> Rig {
        let rig = Rig()
        rig.phone.mac = demoPhone(name: mac)
        await rig.model.activated()
        #expect(rig.model.desk != nil)
        return rig
    }

    private func form(_ rig: Rig, _ key: String) throws -> InvoiceForm {
        let ledger = try #require(rig.model.ledger)
        return try #require(rig.model.desk?.invoice(ledger, key, now: rig.model.now))
    }

    private func bill(_ rig: Rig, _ no: String) throws -> InvoiceState? {
        try #require(rig.model.ledger).invoiceState(no: no)
    }

    private func mark(_ rig: Rig, _ no: String, _ paid: Bool) async throws -> Sent? {
        let ledger = try #require(rig.model.ledger)
        let desk = try #require(rig.model.desk)
        let now = rig.model.now
        return await desk.send(.paid(no)) { try $0.preparePaid(ledger: ledger, no: no, paid: paid, now: now) }
    }

    @Test func issuingGoesThroughTheDraftsFileAndBringsAFile() async throws {
        let rig = try await opened()
        rig.model.open(.invoice(free))
        let form = try form(rig, free)
        let desk = try #require(rig.model.desk)
        let sent = try #require(await desk.send(.invoice) { _ in try form.prepare() })
        #expect(sent.kind == .done)
        let entries = rig.log.entries
        let out = try #require(entries.firstIndex(of: "phone.send"))
        #expect(entries[..<out].contains("shelf.saveDrafts"))
        let file = try #require(sent.file)
        #expect(file.name() == "INV-2026-043.pdf")
        #expect(!file.html().isEmpty)
        #expect(try bill(rig, "INV-2026-043") != nil)
    }

    @Test func issuingShowsTheDoneSheet() async throws {
        let rig = try await opened()
        rig.model.open(.invoice(free))
        #expect(await rig.model.issueInvoice(try form(rig, free)))
        #expect(rig.model.sheet?.id == "issued")
        // Сторінки під шторкою вже немає: інакше змах вертав би до «виставити».
        #expect(rig.model.page == nil)
    }

    @Test func takenNumberKeepsThePageAndWhatWasTyped() async throws {
        let rig = try await opened("number_taken")
        rig.model.open(.invoice(free))
        let form = try form(rig, free)
        rig.model.desk?.fill { form.setText(field: .caddr, text: "Нова адреса") }
        await rig.model.issueInvoice(form)
        #expect(rig.model.sheet == nil)
        #expect(rig.model.page == .invoice(free))
        #expect(rig.model.desk?.notice?.good == false)
        let again = try self.form(rig, free).view()
        #expect(again.caddr.text == "Нова адреса")
        #expect(again.no.text == "INV-2026-044")
    }

    @Test func typedRequisitesSurviveTheLock() async throws {
        let rig = try await opened()
        rig.model.open(.invoice(free))
        let form = try form(rig, free)
        rig.model.desk?.fill { form.setText(field: .creg, text: "87654321") }
        rig.model.lock()
        #expect(!rig.shelf.drafts.isEmpty)
        await rig.model.activated()
        #expect(rig.model.page == .invoice(free))
        #expect(try self.form(rig, free).view().creg.text == "87654321")
    }

    @Test func paymentIsMarkedAndTakenBack() async throws {
        let rig = try await opened()
        #expect(try bill(rig, "2026-041")?.paid == false)
        #expect(try await mark(rig, "2026-041", true)?.kind == .done)
        #expect(try bill(rig, "2026-041")?.paid == true)
        #expect(try await mark(rig, "2026-041", false)?.kind == .done)
        #expect(try bill(rig, "2026-041")?.paid == false)
    }

    @Test func fileOfAnIssuedInvoiceComesBack() async throws {
        let rig = try await opened()
        #expect(try bill(rig, "2026-041")?.hasFile == true)
        let desk = try #require(rig.model.desk)
        let sent = await desk.send(.file("2026-041")) { try $0.prepareFile(no: "2026-041") }
        #expect(sent?.kind == .done)
        #expect(sent?.file?.name() == "2026-041.pdf")
    }
}
