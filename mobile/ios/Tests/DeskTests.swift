import Foundation
import Testing
@testable import Groshi

/// Чернетки й відправлення змін — справжнім мостом, із фальшивим Mac у памʼяті.
@MainActor @Suite(.timeLimit(.minutes(1)))
struct DeskTests {
    private func opened(_ mac: String = "ok") async throws -> Rig {
        let rig = Rig()
        rig.phone.mac = demoPhone(name: mac)
        await rig.model.activated()
        #expect(rig.model.stage == .open)
        #expect(rig.model.desk != nil)
        return rig
    }

    /// Проєкт, який можна правити.
    private func key(_ rig: Rig) throws -> String {
        let ledger = try #require(rig.model.ledger)
        let desk = try #require(rig.model.desk)
        return try #require(desk.projects(ledger, .active).groups.first?.rows.first?.key)
    }

    private func view(_ rig: Rig, _ key: String) throws -> EstimateView {
        let ledger = try #require(rig.model.ledger)
        return try #require(rig.model.desk?.estimate(ledger, key, now: rig.model.now))
    }

    private func rename(_ rig: Rig, _ key: String, _ name: String) throws {
        let ledger = try #require(rig.model.ledger)
        let desk = try #require(rig.model.desk)
        desk.edit(key) { try $0.setField(ledger: ledger, key: key, field: .name, text: name, now: rig.model.now) }
    }

    @discardableResult
    private func save(_ rig: Rig, _ key: String) async throws -> Sent? {
        let ledger = try #require(rig.model.ledger)
        let desk = try #require(rig.model.desk)
        return await desk.save(ledger, key, now: rig.model.now)
    }

    @Test func editReachesTheDiskAfterAPause() async throws {
        let rig = try await opened()
        let key = try key(rig)
        let before = try #require(rig.model.desk?.version)
        try rename(rig, key, "Інша назва")
        #expect(try #require(rig.model.desk?.version) > before)
        #expect(try view(rig, key).name.text == "Інша назва")
        #expect(rig.shelf.drafts.isEmpty)
        await rig.log.wait("clock.sleep")
        rig.time.advance(1)
        await rig.log.wait("shelf.saveDrafts")
        #expect(!rig.shelf.drafts.isEmpty)
    }

    @Test func lockKeepsWhatWasTyped() async throws {
        let rig = try await opened()
        let key = try key(rig)
        rig.model.open(.estimate(key))
        try rename(rig, key, "Набране в дорозі")
        rig.model.lock()
        #expect(!rig.shelf.drafts.isEmpty)
        #expect(rig.model.desk == nil)
        #expect(rig.model.page == nil)
        await rig.model.activated()
        #expect(rig.model.page == .estimate(key))
        #expect(try view(rig, key).name.text == "Набране в дорозі")
        #expect(try view(rig, key).changed)
    }

    @Test func untouchedDraftsAreNotRewrittenOnLock() async throws {
        let rig = try await opened()
        rig.model.lock()
        #expect(!rig.log.has("shelf.saveDrafts"))
    }

    @Test func commandIsOnTheDiskBeforeItLeaves() async throws {
        let rig = try await opened()
        let key = try key(rig)
        try rename(rig, key, "Збережене")
        let sent = try await save(rig, key)
        #expect(sent?.kind == .done)
        let entries = rig.log.entries
        let out = try #require(entries.firstIndex(of: "phone.send"))
        #expect(entries[..<out].contains("shelf.saveDrafts"))
        #expect(entries[out...].contains("shelf.saveDrafts"))
        // Після «готово» — свіжий знімок із новою назвою, і чернетки вже немає.
        #expect(rig.log.count("phone.fetch") == 2)
        #expect(try view(rig, key).name.text == "Збережене")
        #expect(try !view(rig, key).changed)
        #expect(rig.model.desk?.notice?.good == true)
        #expect(rig.model.desk?.action == nil)
    }

    @Test func unwrittenCommandIsNotSent() async throws {
        let rig = try await opened()
        let key = try key(rig)
        try rename(rig, key, "Не ляже на диск")
        rig.shelf.draftsUnwritable = true
        #expect(try await save(rig, key) == nil)
        #expect(!rig.log.has("phone.send"))
        #expect(rig.model.desk?.notice?.good == false)
        // Диск ожив — із замком лягає все, разом із правкою.
        rig.shelf.draftsUnwritable = false
        rig.model.lock()
        #expect(!rig.shelf.drafts.isEmpty)
    }

    @Test func savedPriceStaysWhileTheCopyIsOnItsWay() async throws {
        let rig = try await opened()
        let key = try key(rig)
        try rename(rig, key, "Свіжа назва")
        let gate = Gate()
        rig.phone.fetchGate = gate
        let ledger = try #require(rig.model.ledger)
        let desk = try #require(rig.model.desk)
        let sending = Task { await desk.save(ledger, key, now: rig.model.now) }
        while rig.log.count("phone.fetch") < 2 { await Task.yield() }
        #expect(desk.settling(key))
        #expect(try view(rig, key).name.text == "Свіжа назва")
        // Правка тепер лягла б на стару версію.
        try rename(rig, key, "Запізня")
        #expect(try view(rig, key).name.text == "Свіжа назва")
        gate.open()
        _ = await sending.value
        #expect(!desk.settling(key))
        #expect(try view(rig, key).name.text == "Свіжа назва")
    }

    @Test func answerAfterLockStaysUnconfirmed() async throws {
        let rig = try await opened()
        let key = try key(rig)
        try rename(rig, key, "Летить")
        let gate = Gate()
        rig.phone.sendGate = gate
        let ledger = try #require(rig.model.ledger)
        let desk = try #require(rig.model.desk)
        let sending = Task { await desk.save(ledger, key, now: rig.model.now) }
        await rig.log.wait("phone.send")
        rig.model.lock()
        let left = rig.shelf.drafts
        gate.open()
        #expect(await sending.value == nil)
        #expect(rig.shelf.drafts == left)
        rig.phone.sendGate = nil
        await rig.model.activated()
        let fresh = try #require(rig.model.ledger)
        let waiting = try #require(rig.model.desk?.unconfirmed(fresh))
        #expect(waiting.count == 1)
        // Повтор дізнається, що Mac її вже виконав, і другого разу не робить.
        let handle = try #require(waiting.first?.handle)
        let answer = await rig.model.desk?.send(.retry(handle)) { try $0.retry(handle: handle) }
        #expect(answer?.kind == .done)
        #expect(rig.model.desk?.unconfirmed(fresh).isEmpty == true)
        #expect(try view(rig, key).name.text == "Летить")
    }

    @Test func forgottenChangeIsNotRepeated() async throws {
        let rig = try await opened("no_answer")
        let key = try key(rig)
        try rename(rig, key, "Летить")
        let desk = try #require(rig.model.desk)
        try await save(rig, key)
        let ledger = try #require(rig.model.ledger)
        let row = try #require(desk.unconfirmed(ledger).first)
        await desk.forget(row.handle)
        // Чернетка лишається: зникає лише обіцянка повторити.
        let fresh = try #require(rig.model.ledger)
        #expect(desk.unconfirmed(fresh).isEmpty)
        #expect(try view(rig, key).name.text == "Летить")
    }

    @Test func revokedWhileSendingErasesEverything() async throws {
        let rig = try await opened("revoked")
        let key = try key(rig)
        rig.model.open(.estimate(key))
        try rename(rig, key, "Пізно")
        #expect(try await save(rig, key) == nil)
        await rig.model.wiping?.value
        #expect(rig.model.stage == .gone(.revoked))
        #expect(rig.shelf.drafts.isEmpty)
        #expect(rig.model.page == nil)
    }

    @Test func refusalKeepsTheDraft() async throws {
        let rig = try await opened("off")
        let key = try key(rig)
        try rename(rig, key, "Лишається")
        #expect(try await save(rig, key)?.kind == .off)
        #expect(try view(rig, key).name.text == "Лишається")
        #expect(rig.model.desk?.notice?.good == false)
    }

    @Test func newProjectKeepsItsPage() async throws {
        let rig = try await opened()
        let ledger = try #require(rig.model.ledger)
        let desk = try #require(rig.model.desk)
        let now = rig.model.now
        let made = desk.edit { try $0.newFromTemplate(ledger: ledger, template: 0, client: "Lumen Studio", now: now) }
        let key = try #require(made).key
        rig.model.open(.estimate(key))
        try rename(rig, key, "Щойно пораховане")
        let sent = try #require(try await save(rig, key))
        #expect(sent.kind == .done)
        let saved = try #require(sent.project)
        #expect(saved != key)
        #expect(rig.model.page == .estimate(saved))
        #expect(try view(rig, saved).name.text == "Щойно пораховане")
    }

    @Test func onlyOneThingFliesAtATime() async throws {
        let rig = try await opened()
        let key = try key(rig)
        try rename(rig, key, "Раз")
        let gate = Gate()
        rig.phone.sendGate = gate
        let ledger = try #require(rig.model.ledger)
        let desk = try #require(rig.model.desk)
        let first = Task { await desk.save(ledger, key, now: rig.model.now) }
        await rig.log.wait("phone.send")
        #expect(desk.action == .save(key))
        #expect(try await save(rig, key) == nil)
        #expect(rig.log.count("phone.send") == 1)
        gate.open()
        #expect(await first.value?.kind == .done)
    }

    @Test func brokenDraftsAreErasedOnlyOnRequest() async throws {
        let rig = Rig()
        rig.phone.mac = demoPhone(name: "ok")
        rig.shelf.drafts = Data([1, 2, 3])
        await rig.model.activated()
        #expect(rig.model.stage == .open)
        #expect(rig.model.desk == nil)
        #expect(rig.model.draftsBroken)
        #expect(rig.shelf.drafts == Data([1, 2, 3]))
        await rig.model.eraseBrokenDrafts()
        #expect(rig.shelf.drafts.isEmpty)
        #expect(rig.model.desk != nil)
        #expect(!rig.model.draftsBroken)
    }

    @Test func wipeWritesNothingBack() async throws {
        let rig = try await opened()
        let key = try key(rig)
        rig.model.open(.estimate(key))
        try rename(rig, key, "Зникне")
        rig.model.wipe()
        await rig.model.wiping?.value
        #expect(rig.model.stage == .gone(.wiped))
        #expect(!rig.log.has("shelf.saveDrafts"))
        #expect(rig.shelf.drafts.isEmpty)
    }

    @Test func expiryTakesDraftsButLostMarksDoNot() async throws {
        let rig = Rig()
        rig.phone.mac = demoPhone(name: "ok")
        rig.shelf.drafts = Data([5])
        rig.shelf.marks = nil
        rig.vault.openFailure = .cancelled
        await rig.model.activated()
        #expect(rig.log.has("shelf.eraseCopy"))
        #expect(rig.shelf.drafts == Data([5]))
        let old = Rig.now - 15 * 86_400
        rig.shelf.marks = Marks(contact: old, savedAt: old, seen: old)
        await rig.model.activated()
        #expect(rig.shelf.drafts.isEmpty)
    }
}
