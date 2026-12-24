import Testing
@testable import Groshi

/// Мить знімка з `demo.json`.
private let now: Int64 = 1_797_923_640

/// Зміни операцій, боргів і підписок: від дотику до нового знімка, справжнім мостом і з фальшивим Mac.
@MainActor @Suite(.timeLimit(.minutes(1)))
struct EntryTests {
    private func opened(_ mac: String = "ok") async throws -> (rig: Rig, desk: Desk) {
        let rig = Rig()
        rig.phone.mac = demoPhone(name: mac)
        await rig.model.activated()
        return (rig, try #require(rig.model.desk))
    }

    private func ledger(_ rig: Rig) throws -> Ledger { try #require(rig.model.ledger) }

    /// Перша операція, яку можна змінити і яка підходить.
    private func op(_ rig: Rig, _ fits: (OpEdit) -> Bool) throws -> (at: UInt32, edit: OpEdit) {
        let ledger = try ledger(rig)
        for at in UInt32(0)..<200 {
            if let edit = ledger.opCard(id: at, now: now)?.edit, fits(edit) { return (at, edit) }
        }
        throw Boom()
    }

    private func set(_ rig: Rig, _ kind: FormKind, _ id: FormFieldId, _ text: String) throws {
        let (desk, ledger) = (try #require(rig.model.desk), try ledger(rig))
        #expect(desk.edit { $0.setForm(ledger: ledger, kind: kind, id: id, text: text, now: now) } != nil)
    }

    private func send(_ rig: Rig, _ kind: FormKind) async throws -> Sent? {
        let (desk, ledger) = (try #require(rig.model.desk), try ledger(rig))
        return await desk.submit(ledger, kind, now: now)
    }

    /// Після зміни місця в списку зсуваються: картка мусить лишитися на своїй операції.
    @Test func cardFollowsItsOperationIntoTheNewSnapshot() async throws {
        let (rig, desk) = try await opened()
        let (at, edit) = try op(rig) { _ in true }
        let title = try #require(try ledger(rig).opCard(id: at, now: now)).title
        try set(rig, .cash, .name, "Ринок")
        try set(rig, .cash, .amount, "350")
        #expect(try await send(rig, .cash)?.kind == .done)
        let fresh = try ledger(rig)
        let moved = try #require(fresh.findOp(id: edit.id))
        #expect(moved != at)
        #expect(fresh.opCard(id: moved, now: now)?.title == title)
        #expect(desk.undo(fresh)?.place == .operations)
    }

    @Test func categoryNoteAndTagShowInTheCard() async throws {
        let (rig, desk) = try await opened()
        let (_, edit) = try op(rig) { !$0.tags.isEmpty && $0.debt == nil && $0.tags.allSatisfy { !$0.on } }
        let card = { try #require(try self.ledger(rig).findOp(id: edit.id).flatMap { try self.ledger(rig).opCard(id: $0, now: now) }) }

        try set(rig, .opCategory(op: edit.id), .category, "Подарунки")
        #expect(try await send(rig, .opCategory(op: edit.id))?.kind == .done)
        #expect(try card().cat.hasPrefix("Подарунки"))
        #expect(desk.last?.op == edit.id)

        try set(rig, .opNote(op: edit.id), .note, "перший рядок\nдругий")
        #expect(try await send(rig, .opNote(op: edit.id))?.kind == .done)
        #expect(try card().rows.contains { $0.text == "перший рядок\nдругий" })

        try set(rig, .opDebt(op: edit.id), .who, "Марко")
        #expect(try await send(rig, .opDebt(op: edit.id))?.kind == .done)
        #expect(try card().edit?.debt?.who == "Марко")

        // Остання зміна скасовується, попередні лишаються.
        let ledger = try ledger(rig)
        await desk.send(.undo) { try $0.prepareUndo(ledger: ledger) }
        #expect(try card().edit?.debt == nil)
        #expect(try card().cat.hasPrefix("Подарунки"))
    }

    @Test func typedSurvivesTheLockAndGoesAwayOnceSent() async throws {
        let (rig, _) = try await opened()
        try set(rig, .newDebt, .who, "Оля")
        rig.model.lock()
        await rig.model.activated()
        let desk = try #require(rig.model.desk)
        #expect(desk.entry(try ledger(rig), .newDebt, now: now)?.typed == true)
        #expect(try await send(rig, .newDebt) == nil, "без суми не відправляється")
        try set(rig, .newDebt, .amount, "1 200")
        #expect(try await send(rig, .newDebt)?.kind == .done)
        #expect(desk.entry(try ledger(rig), .newDebt, now: now)?.typed == false)
        #expect(try ledger(rig).debts(now: now).people.contains { $0.who == "Оля" })
    }

    /// Міст забуває набране з відповіддю Mac, а новий знімок ще їде: шторка на очах порожніла б.
    @Test func sentFormStaysOnScreenUntilTheNewSnapshot() async throws {
        let (rig, desk) = try await opened()
        try set(rig, .newDebt, .who, "Оля")
        try set(rig, .newDebt, .amount, "1 200")
        let ledger = try ledger(rig), gate = Gate()
        rig.phone.fetchGate = gate
        let sent = Task { await desk.submit(ledger, .newDebt, now: now) }
        while desk.notice?.good != true { await Task.yield() }
        #expect(desk.entry(ledger, .newDebt, now: now)?.fields.first?.field.text == "Оля")
        #expect(desk.entry(ledger, .newDebt, now: now)?.hint == nil)
        gate.open()
        #expect(await sent.value?.kind == .done)
        #expect(desk.entry(try self.ledger(rig), .newDebt, now: now)?.typed == false)
    }

    /// Mac записав 100, а відповідь загубилась; людина виправила на 150. Повтор приносить «готово»
    /// про ту саму сотню, тож шторка не сміє видати за записане нове.
    @Test func answerToTheOldTryKeepsTheNewTextWaiting() async throws {
        let (rig, desk) = try await opened("no_answer")
        try set(rig, .cash, .name, "Ринок")
        try set(rig, .cash, .amount, "100")
        #expect(try await send(rig, .cash)?.kind != .done)
        try set(rig, .cash, .amount, "150")
        #expect(try await send(rig, .cash)?.kind == .done)
        #expect(desk.waits(try ledger(rig), .cash, now: now))
        #expect(desk.notice?.text.text.contains("ще раз") == true)
        #expect(try await send(rig, .cash)?.kind == .done)
        #expect(!desk.waits(try ledger(rig), .cash, now: now))
    }

    @Test func foundSubscriptionBecomesMineOrGoesAway() async throws {
        for mine in [true, false] {
            let (rig, desk) = try await opened()
            let ledger = try ledger(rig)
            let key = try #require(ledger.regulars(now: now).finds.first?.key)
            #expect(ledger.regularCard(now: now, key: key)?.canAnswer == true)
            await desk.send(.find(key, mine: mine)) { try $0.prepareFind(ledger: ledger, key: key, mine: mine) }
            #expect(desk.notice?.good == true)
            let fresh = try self.ledger(rig).regulars(now: now)
            #expect(!fresh.finds.contains { $0.key == key })
            #expect((mine ? fresh.active + fresh.stopped : fresh.off).contains { $0.key == key })
            #expect(desk.undo(try self.ledger(rig))?.place == .subscriptions)
        }
    }

    @Test func returnedDebtMovesBetweenLists() async throws {
        let (rig, desk) = try await opened()
        let ledger = try ledger(rig)
        let key = try #require(ledger.debts(now: now).people.flatMap(\.items).compactMap(\.key).first)
        rig.model.presentDebt(key, periods: Periods(), tab: .constant(.bills))
        await desk.send(.returned(key)) { try $0.prepareDebtBack(ledger: ledger, key: key, back: true) }
        #expect(desk.notice?.good == true)
        #expect(rig.model.sheet?.id == "debt-\(key)")
        let fresh = try self.ledger(rig)
        #expect(fresh.debts(now: now).back.contains { $0.key == key })
        #expect(fresh.debtCard(key: key, now: now)?.back == true)
        #expect(desk.undo(fresh)?.place == .debts)
    }

    @Test func refundTakesThePurchaseItWasFor() async throws {
        let (rig, desk) = try await opened()
        let ledger = try ledger(rig)
        let edit = try op(rig) { $0.refund == false && !ledger.refundPicks(op: $0.id, now: now).isEmpty }.edit
        let pick = try #require(ledger.refundPicks(op: edit.id, now: now).first)
        await desk.send(.refund(edit.id)) {
            try $0.prepareRefund(ledger: ledger, op: edit.id, refund: true, of: pick.op)
        }
        #expect(desk.notice?.good == true)
        let fresh = try self.ledger(rig)
        let card = try #require(fresh.findOp(id: edit.id).flatMap { fresh.opCard(id: $0, now: now) })
        #expect(card.edit?.refund == true)
        #expect(card.rows.compactMap(\.link).contains { $0 == fresh.findOp(id: pick.op) })
    }

    /// Видаленої картки вже нема: на її місці — що сталося й «Скасувати», яке справді повертає.
    @Test func deletedOperationLeavesTheWayBack() async throws {
        let (rig, desk) = try await opened()
        let (at, edit) = try op(rig) { $0.delete != nil }
        rig.model.presentOp(at, in: try ledger(rig), periods: Periods(), tab: .constant(.ops))
        await rig.model.deleteOp(edit.id)
        #expect(rig.model.sheet?.id == "done")
        #expect(try ledger(rig).findOp(id: edit.id) == nil)
        rig.model.takeBack(desk)
        while try ledger(rig).findOp(id: edit.id) == nil { await Task.yield() }
        #expect(desk.last == .undo && desk.notice?.good == true)
    }

    /// Mac не дозволив: картка стоїть, причина в ній, операція на місці.
    @Test func refusedDeletionStaysInTheCard() async throws {
        let (rig, desk) = try await opened("invalid")
        let (at, edit) = try op(rig) { $0.delete != nil }
        rig.model.presentOp(at, in: try ledger(rig), periods: Periods(), tab: .constant(.ops))
        let card = rig.model.sheet?.id
        await rig.model.deleteOp(edit.id)
        #expect(rig.model.sheet?.id == card)
        #expect(desk.notice?.good == false)
        #expect(try ledger(rig).findOp(id: edit.id) == at)
    }

    /// Поки команда летіла, картку закрили: нової шторки не буде, а операції вже нема.
    @Test func deletingWithTheCardClosedShowsNothing() async throws {
        let (rig, _) = try await opened()
        let (_, edit) = try op(rig) { $0.delete != nil }
        await rig.model.deleteOp(edit.id)
        #expect(rig.model.sheet == nil)
        #expect(try ledger(rig).findOp(id: edit.id) == nil)
    }

    /// Mac ходить у банк хвилинами: апка сама перепитує й сама ж перестає.
    @Test func bankIsFollowedUntilTheMacIsDone() async throws {
        let (rig, desk) = try await opened()
        #expect(try ledger(rig).bank()?.busy == false)
        rig.model.askBank()
        await rig.log.wait("phone.send")
        while rig.model.bankTask == nil { await Task.yield() }
        #expect(try ledger(rig).bank()?.busy == true)
        #expect(desk.last == .bank && desk.notice?.good == true)
        let task = try #require(rig.model.bankTask)
        let fetched = rig.log.count("phone.fetch")
        while rig.log.count("phone.fetch") == fetched {
            rig.time.advance(30)
            await Task.yield()
        }
        await task.value
        #expect(try ledger(rig).bank()?.busy == false)
        #expect(desk.notice == nil)
    }

    @Test func lockStopsFollowingTheBank() async throws {
        let (rig, _) = try await opened()
        rig.model.askBank()
        while rig.model.bankTask == nil { await Task.yield() }
        let task = try #require(rig.model.bankTask)
        rig.model.lock()
        await task.value
        #expect(rig.model.ledger == nil)
    }

    @Test func withoutPermissionNothingIsOffered() async throws {
        let (rig, desk) = try await opened("locked")
        let ledger = try ledger(rig)
        #expect(!ledger.canEdit() && ledger.bank() == nil)
        #expect((UInt32(0)..<20).allSatisfy { ledger.opCard(id: $0, now: now)?.edit == nil })
        #expect(!ledger.debts(now: now).canAdd && !ledger.regulars(now: now).canAdd)
        #expect(desk.entry(ledger, .cash, now: now) == nil)
    }
}
