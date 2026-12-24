import Foundation
import Testing
@testable import Groshi

/// На «Пораднику» екран не гасне, тож апка сама рахує, скільки до неї не торкались.
@MainActor @Suite(.timeLimit(.minutes(1)))
struct ReadingTests {
    /// Чекає, доки таймер засне вчергове: `CallLog.wait` помічає лише перший раз.
    private func asleep(_ rig: Rig, _ times: Int) async {
        while rig.log.count("clock.sleep") < times { await Task.yield() }
    }

    @Test func threeMinutesWithoutTouchesLock() async {
        let rig = await Rig.opened()
        rig.model.reading = true
        #expect(rig.log.count("awake true") == 1)
        await asleep(rig, 1)
        rig.time.advance(179)
        #expect(rig.model.stage == .open)
        rig.time.advance(1)
        await rig.model.readingTimer?.value
        #expect(rig.model.stage == .locked)
        #expect(rig.model.ledger == nil)
        #expect(!rig.model.reading)
        #expect(rig.log.count("awake false") == 1)
    }

    @Test func aTouchStartsTheCountAnew() async {
        let rig = await Rig.opened()
        rig.model.reading = true
        await asleep(rig, 1)
        rig.time.advance(170)
        rig.model.touched()
        rig.time.advance(10)
        await asleep(rig, 2)
        #expect(rig.model.stage == .open)
        rig.time.advance(169)
        #expect(rig.model.stage == .open)
        rig.time.advance(1)
        await rig.model.readingTimer?.value
        #expect(rig.model.stage == .locked)
    }

    @Test func leavingTheTabGivesTheScreenBack() async {
        let rig = await Rig.opened()
        rig.model.reading = true
        await asleep(rig, 1)
        let timer = rig.model.readingTimer
        rig.model.reading = false
        #expect(rig.log.count("awake false") == 1)
        await timer?.value
        rig.time.advance(600)
        #expect(rig.model.stage == .open)
    }

    @Test func leavingTheAppLocksAsAlways() async {
        let rig = await Rig.opened()
        rig.model.reading = true
        await asleep(rig, 1)
        rig.model.resigned()
        await asleep(rig, 2)
        rig.time.advance(10)
        await rig.model.idleTimer?.value
        #expect(rig.model.stage == .locked)
        #expect(!rig.model.reading)
    }

    /// Приспаний таймер не спрацював: перевіряє повернення.
    @Test func aSleptThroughLimitLocksOnReturn() async {
        let rig = await Rig.opened()
        rig.vault.openFailure = .cancelled
        rig.model.reading = true
        await asleep(rig, 1)
        rig.time.pass(180)
        rig.model.lockIfIdle()
        #expect(rig.model.stage == .locked)
    }
}
