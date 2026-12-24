import Foundation
import Testing
@testable import Groshi

/// Питання Порадникові: чернетки справжні, а Mac відповідає за написаним.
@MainActor @Suite(.timeLimit(.minutes(1)))
struct TalkTests {
    private func opened(_ answers: (lives: [Live], end: Answered)...) async throws -> (Rig, Talk, Ledger) {
        let rig = await Rig.opened()
        rig.phone.answers = answers
        return (rig, try #require(rig.model.talk), try #require(rig.model.ledger))
    }

    private func text(_ text: String) -> [TextBlock] {
        [.text(runs: [Run(text: text, hidden: text.covered(true), bold: false, code: false)])]
    }

    private func live(_ body: String, chat: String? = "c9") -> Live {
        Live(body: body.isEmpty ? [] : text(body), looks: nil, chat: chat)
    }

    private func said(_ mine: Bool, _ body: String) -> SaidView {
        SaidView(mine: mine, body: text(body), note: nil, error: nil)
    }

    private func chat(live: String? = nil, _ msgs: [SaidView], tail: String = "") -> ChatView {
        ChatView(title: Phrase(text: "Т", hidden: "Т"), sub: "", live: live, msgs: msgs,
                 tail: tail.isEmpty ? [] : text(tail))
    }

    private func until(_ what: () -> Bool) async {
        while !what(), !Task.isCancelled { await Task.yield() }
    }

    @Test func questionIsOnTheDiskBeforeItLeaves() async throws {
        let (rig, talk, ledger) = try await opened(([live(""), live("Готово")], .done))
        rig.model.desk?.setQuestion(nil, "Куди йдуть гроші?")
        rig.model.open(.chat(nil))
        await talk.send(ledger, nil)
        let entries = rig.log.entries
        let out = try #require(entries.firstIndex(of: "phone.ask"))
        #expect(entries[..<out].contains("shelf.saveDrafts"))
        // Нова розмова дістала номер, а відповідь дочекалася знімка, взятого вже після неї.
        #expect(rig.model.page == .chat("c9"))
        #expect(rig.log.count("phone.fetch") == 2)
        #expect(talk.answer == nil && rig.model.desk?.asked() == nil)
        #expect(rig.model.desk?.question(nil) == "")
    }

    @Test func readyQuestionLeavesTheTypedOne() async throws {
        let (rig, talk, ledger) = try await opened(([live("Так")], .done))
        rig.model.desk?.setQuestion(nil, "Недописане")
        await talk.send(ledger, nil, "Готове питання")
        #expect(rig.log.count("phone.ask") == 1)
        #expect(rig.model.desk?.question(nil) == "Недописане")
    }

    @Test func unwrittenQuestionStaysInTheField() async throws {
        let (rig, talk, ledger) = try await opened()
        rig.model.desk?.setQuestion(nil, "Питання")
        rig.shelf.draftsUnwritable = true
        await talk.send(ledger, nil)
        #expect(!rig.log.has("phone.ask"))
        #expect(rig.model.desk?.question(nil) == "Питання")
        #expect(rig.model.desk?.notice?.good == false)
        #expect(!talk.running && !talk.sending)
    }

    @Test func refusalGivesTheQuestionBack() async throws {
        let (rig, talk, ledger) = try await opened(([], .refused(why: "Порадник зайнятий")))
        rig.model.desk?.setQuestion(nil, "Питання")
        await talk.send(ledger, nil)
        #expect(rig.model.desk?.question(nil) == "Питання")
        #expect(rig.model.desk?.notice?.text.text == "Порадник зайнятий")
        #expect(talk.answer == nil)
        #expect(rig.log.count("phone.fetch") == 1)
    }

    @Test func lostAnswerIsPickedUpWithNewData() async throws {
        let (rig, talk, ledger) = try await opened(([live("Пів")], .lost(why: "немає мережі")), ([live("Ціла")], .done))
        rig.model.desk?.setQuestion(nil, "Питання")
        await talk.send(ledger, nil)
        #expect(talk.answer?.end == .lost(why: "немає мережі"))
        #expect(talk.answer?.body == text("Пів"))
        #expect(rig.model.desk?.asked() != nil)
        await rig.model.refresh()
        await rig.log.wait("phone.follow")
        await until { talk.answer == nil }
        #expect(rig.log.count("phone.ask") == 1)
        #expect(rig.model.desk?.asked() == nil)
    }

    /// Відповідь зі знімка: у чернетках її немає, але «Перевірити ще раз» має працювати й тут.
    @Test func lostWatchCanBeTriedAgain() async throws {
        let (rig, talk, _) = try await opened(([live("Пів")], .lost(why: "немає мережі")), ([live("Ціла")], .done))
        await talk.watch("c9", "ab")
        #expect(talk.answer?.end == .lost(why: "немає мережі"))
        #expect(talk.answer?.body == text("Пів"))
        await talk.resume()
        #expect(rig.log.count("phone.follow") == 2 && rig.log.count("phone.ask") == 0)
        #expect(talk.answer == nil && rig.model.desk?.notice == nil)
    }

    @Test func choiceGoesWithEveryQuestionAndSurvivesTheLock() async throws {
        let (rig, talk, ledger) = try await opened(([live("Так")], .done), ([live("Так")], .done))
        let desk = try #require(rig.model.desk)
        #expect(desk.pick(ledger, nil)?.mac == nil)
        desk.edit { $0.pickModel(ledger: ledger, chat: nil, id: "default") }
        desk.edit { $0.pickEffort(ledger: ledger, chat: nil, id: "high") }
        #expect(desk.pick(ledger, nil)?.line == "Default (recommended) · високий")
        desk.setQuestion(nil, "Набране")
        await talk.send(ledger, nil)
        rig.model.lock()
        await rig.model.activated()
        let after = try #require(rig.model.ledger)
        await rig.model.talk?.send(after, nil, "Готове")
        #expect(rig.phone.heard.map(\.model) == ["default", "default"])
        #expect(rig.phone.heard.map(\.effort) == ["high", "high"])
    }

    @Test func untouchedChoiceIsLeftToTheMac() async throws {
        let (rig, talk, ledger) = try await opened(([live("Так")], .done))
        await talk.send(ledger, nil, "Готове")
        let asked = try #require(rig.phone.heard.first)
        #expect(asked.model == nil && asked.effort == nil)
    }

    @Test func lockLeavesTheAnswerToTheMac() async throws {
        let (rig, talk, ledger) = try await opened(([live("Пів")], .closed), ([live("Ціла")], .done))
        let gate = Gate()
        rig.phone.answerGate = gate
        rig.model.desk?.setQuestion(nil, "Питання")
        rig.model.open(.chat(nil))
        let asking = Task { await talk.send(ledger, nil) }
        await until { talk.answer?.body.isEmpty == false }
        rig.model.lock()
        #expect(talk.answer == nil && rig.model.talk == nil)
        gate.open()
        await asking.value
        #expect(rig.log.count("phone.fetch") == 1)
        gate.open()
        await rig.model.activated()
        #expect(rig.model.page == .chat("c9"))
        await rig.log.wait("phone.follow")
        await until { rig.model.desk?.asked() == nil && rig.model.talk?.answer == nil }
        #expect(rig.log.count("phone.ask") == 1)
    }

    @Test func questionTheMacNeverGotIsAskedAgain() async throws {
        let (rig, talk, ledger) = try await opened(([], .lost(why: "немає мережі")), ([], .missing), ([live("Так")], .done))
        rig.model.desk?.setQuestion(nil, "Питання")
        await talk.send(ledger, nil)
        await talk.resume()
        #expect(rig.log.count("phone.ask") == 2 && rig.log.count("phone.follow") == 1)
        #expect(rig.model.desk?.asked() == nil && talk.answer == nil)
    }

    @Test func stopWaitsForTheMac() async throws {
        let (rig, talk, ledger) = try await opened(([live("Пів")], .stopped))
        let gate = Gate()
        rig.phone.answerGate = gate
        rig.phone.stops = false
        rig.model.desk?.setQuestion(nil, "Питання")
        let asking = Task { await talk.send(ledger, nil) }
        await until { talk.answer?.body.isEmpty == false }
        await talk.stop()
        #expect(talk.running && !talk.stopping)
        #expect(rig.model.desk?.notice != nil)
        rig.phone.stops = true
        await talk.stop()
        #expect(talk.running && talk.stopping)
        gate.open()
        await asking.value
        #expect(!talk.running && !talk.stopping)
    }

    @Test func revokedInTheMiddleErasesEverything() async throws {
        let (rig, talk, ledger) = try await opened(([live("Пів")], .revoked))
        rig.model.desk?.setQuestion(nil, "Питання")
        await talk.send(ledger, nil)
        await rig.model.wiping?.value
        #expect(rig.model.stage == .gone(.revoked))
        #expect(rig.vault.keys == nil && rig.shelf.drafts.isEmpty)
    }

    /// Знімок, який почали брати до кінця відповіді, її ще не має.
    @Test func olderSnapshotDoesNotHideTheAnswer() async throws {
        let (rig, talk, ledger) = try await opened(([live("Ціла")], .done))
        rig.phone.fetchFailure = PhoneError.Unreachable(why: "немає мережі")
        rig.model.desk?.setQuestion(nil, "Питання")
        await talk.send(ledger, nil)
        let id = try #require(talk.answered)
        talk.landed(nil)
        #expect(talk.answer?.body == text("Ціла"))
        talk.landed(id)
        #expect(talk.answer == nil)
    }

    @Test func everyMessageIsDrawnOnce() {
        let old = [said(true, "А"), said(false, "Б")]
        let new = Talk.Answer(id: "i", chat: "c", question: text("В"), before: 2, body: text("Г"))
        let want = [text("А"), text("Б"), text("В"), text("Г")]
        #expect(new.lines(chat(old)).map(\.body) == want)
        #expect(new.lines(chat(live: "i", old + [said(true, "В")], tail: "Г…")).map(\.body) == want)
        #expect(new.lines(chat(old + [said(true, "В"), said(false, "Г")])).map(\.body) == want)
        // Після замка кількість невідома: питання впізнається за текстом.
        let back = Talk.Answer(id: "i", chat: "c", question: text("В"), before: nil, body: text("Г"))
        #expect(back.lines(chat(old + [said(true, "В"), said(false, "Г")])).map(\.body) == want)
        #expect(back.lines(chat(old)).map(\.body) == want)
        // Стежимо за тим, що показав знімок, доки він сам не принесе кінець.
        let seen = Talk.Answer(id: "i", chat: "c", question: [], before: nil)
        #expect(seen.lines(chat(live: "i", old + [said(true, "В")], tail: "Г")).map(\.body) == want)
        #expect(seen.lines(chat(old + [said(true, "В"), said(false, "Г")])).map(\.body) == want)
        #expect(new.lines(nil).map(\.mine) == [true, false])
    }

    @Test func newChatIsNotDrawnInsideAnother() async throws {
        let (rig, talk, ledger) = try await opened(([live("", chat: nil)], .lost(why: "немає мережі")))
        rig.model.desk?.setQuestion(nil, "Питання")
        await talk.send(ledger, nil)
        #expect(talk.answer(in: nil, known: false) != nil)
        #expect(talk.answer(in: "інша", known: true) == nil)
    }

    @Test func hiddenDigitsAreOneWord() {
        #expect("Витрачено •• ••• ₴ за •• днів".voiced == "Витрачено \(hiddenSpoken()) ₴ за \(hiddenSpoken()) днів")
        #expect("A5".covered(true) == "A•" && "A5".covered(false) == "A5")
    }
}
