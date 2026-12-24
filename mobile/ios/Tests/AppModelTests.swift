import Foundation
import Testing
@testable import Groshi

// Ліміт: зламана умова інакше вішає прогін, а не валить тест.
@MainActor @Suite(.timeLimit(.minutes(1)))
struct AppModelTests {
    @Test func backgroundForgetsEverything() async {
        let rig = await Rig.opened()
        #expect(rig.model.ledger != nil)
        rig.model.lock()
        #expect(rig.model.stage == .locked)
        #expect(rig.model.ledger == nil)
        await rig.model.refresh()
        #expect(rig.log.count("phone.fetch") == 1)
    }

    @Test func tenSecondsInactiveLocks() async {
        let rig = await Rig.opened()
        rig.model.resigned()
        await rig.log.wait("clock.sleep")
        rig.time.advance(10)
        await rig.model.idleTimer?.value
        #expect(rig.model.stage == .locked)
        #expect(rig.model.ledger == nil)

        // Апку приспали, таймер не спрацював: звірка часу при поверненні.
        let asleep = await Rig.opened()
        asleep.vault.openFailure = .cancelled
        asleep.model.resigned()
        asleep.time.pass(10)
        await asleep.model.activated()
        #expect(asleep.model.stage == .locked)
        #expect(asleep.log.count("vault.open") == 2)
    }

    @Test func nineSecondsDoNot() async {
        let rig = await Rig.opened()
        rig.model.resigned()
        await rig.log.wait("clock.sleep")
        rig.time.advance(9)
        await rig.model.activated()
        #expect(rig.model.stage == .open)
        rig.time.advance(60)
        await rig.model.idleTimer?.value
        #expect(rig.model.stage == .open)
    }

    @Test func facePromptDoesNotLock() async {
        let rig = Rig()
        let gate = AsyncGate()
        rig.vault.openGate = gate
        let asking = Task { await rig.model.activated() }
        await rig.log.wait("vault.open")
        rig.model.resigned()
        rig.time.advance(60)
        rig.model.lockIfIdle()
        gate.open()
        await asking.value
        await rig.model.activated()
        #expect(rig.model.stage == .open)
    }

    @Test func expiredCopyIsErasedBeforeFaceID() async throws {
        let rig = Rig()
        let old = Rig.now - 15 * 86_400
        rig.shelf.marks = Marks(contact: old, savedAt: old, seen: old)
        await rig.model.activated()
        let erased = try #require(rig.log.entries.firstIndex(of: "shelf.eraseCopy"))
        let asked = try #require(rig.log.entries.firstIndex(of: "vault.open"))
        #expect(erased < asked)
        #expect(!rig.log.has("phone.openCopy"))
    }

    @Test func expiredCopyIsErasedEvenWithoutFacePrompt() async {
        let rig = await Rig.opened()
        rig.model.lock(manual: true)
        let old = Rig.now - 15 * 86_400
        rig.shelf.marks = Marks(contact: old, savedAt: old, seen: old)
        rig.shelf.copy = Data([9])
        await rig.model.activated()
        #expect(rig.shelf.copy == nil)
        #expect(rig.log.count("vault.open") == 1)
    }

    @Test func copyFirstThenFreshData() async throws {
        let rig = Rig()
        let gate = Gate()
        rig.phone.fetchGate = gate
        let start = Task { await rig.model.activated() }
        await rig.log.wait("phone.fetch")
        #expect(rig.model.ledger === rig.phone.copy)
        gate.open()
        await start.value
        #expect(rig.model.ledger === rig.phone.fresh)
        let save = try #require(rig.log.entries.firstIndex(of: "shelf.save"))
        #expect(rig.log.entries[save...].contains("shelf.write"))
        #expect(rig.shelf.marks?.savedAt == 1_000_500)
    }

    @Test func offlineKeepsCopy() async {
        let rig = Rig()
        rig.phone.fetchFailure = PhoneError.Unreachable(why: "немає мережі")
        await rig.model.activated()
        #expect(rig.model.ledger === rig.phone.copy)
        #expect(rig.model.reach == .offline)
        #expect(rig.model.note == "Mac не відповідає")
    }

    @Test func revokedErasesKeyCopyAndMarks() async {
        let rig = Rig()
        rig.phone.fetchFailure = PhoneError.Revoked
        await rig.model.activated()
        #expect(rig.log.erasures == ["vault.erase", "shelf.eraseMarks", "shelf.eraseCopy", "shelf.eraseDrafts"])
        #expect(rig.model.stage == .gone(.revoked))
        #expect(rig.model.wipeState == .idle)
        #expect(rig.model.ledger == nil)
    }

    @Test(arguments: [
        PhoneError.BadQr, .WrongBuild, .Unreachable(why: "x"), .Denied, .NotReady, .NeedUpdate, .BadKeys,
        .BadCopy, .Other(why: "x"),
    ])
    func otherErrorsEraseNothing(_ error: PhoneError) async {
        let rig = await Rig.opened()
        rig.phone.fetchFailure = error
        await rig.model.refresh()
        #expect(rig.log.erasures.isEmpty)
        #expect(rig.model.stage == .open)
        #expect(rig.model.note != nil)
    }

    @Test func answerAfterLockIsDropped() async {
        let rig = Rig()
        rig.shelf.copy = nil
        let gate = Gate()
        rig.phone.fetchGate = gate
        let start = Task { await rig.model.activated() }
        await rig.log.wait("phone.fetch")
        rig.model.lock()
        gate.open()
        await start.value
        #expect(rig.model.stage == .locked)
        #expect(rig.model.ledger == nil)
        #expect(!rig.log.has("shelf.save"))
    }

    @Test func revokedAfterLockStillErases() async {
        let rig = Rig()
        let gate = Gate()
        rig.phone.fetchGate = gate
        rig.phone.fetchFailure = PhoneError.Revoked
        let start = Task { await rig.model.activated() }
        await rig.log.wait("phone.fetch")
        rig.model.lock()
        gate.open()
        await start.value
        #expect(rig.log.erasures == ["vault.erase", "shelf.eraseMarks", "shelf.eraseCopy", "shelf.eraseDrafts"])
        #expect(rig.model.stage == .gone(.revoked))
    }

    @Test func lockDuringFacePromptReadsNoKey() async {
        let rig = Rig()
        let gate = AsyncGate()
        rig.vault.openGate = gate
        let start = Task { await rig.model.activated() }
        await rig.log.wait("vault.open")
        rig.model.lock()
        gate.open()
        await start.value
        #expect(!rig.log.has("vault.read"))
        #expect(rig.model.stage == .locked)
        #expect(rig.model.note == nil)
    }

    @Test func faceIsAskedOncePerReturn() async {
        let rig = Rig()
        rig.vault.openFailure = .face(.authenticationFailed)
        await rig.model.activated()
        #expect(rig.model.note == "Обличчя не впізнано")
        // Закриття запиту обличчя теж робить апку активною.
        await rig.model.activated()
        #expect(rig.log.count("vault.open") == 1)
        rig.model.lock()
        await rig.model.activated()
        #expect(rig.log.count("vault.open") == 2)
        rig.model.lock(manual: true)
        await rig.model.activated()
        #expect(rig.log.count("vault.open") == 2)
    }

    @Test func lockedOutFaceSaysWhatToDo() async {
        let rig = Rig()
        rig.vault.openFailure = .face(.biometryLockout)
        await rig.model.activated()
        #expect(rig.model.note == "Face ID заблоковано. Замкніть iPhone і відкрийте його код-паролем")
        #expect(rig.log.erasures.isEmpty)
    }

    @Test func cancelledFaceStaysLockedAndSilent() async {
        let rig = Rig()
        rig.vault.openFailure = .cancelled
        await rig.model.activated()
        #expect(rig.model.stage == .locked)
        #expect(rig.model.note == nil)
        #expect(!rig.model.busy)
        #expect(!rig.model.canStartOver)
        #expect(rig.log.erasures.isEmpty)
    }

    @Test func brokenKeyOffersWayOut() async {
        let refused = Rig()
        refused.vault.openFailure = .os(-25293)
        await refused.model.activated()
        #expect(refused.model.note == "Ключ не відкрився. Спробуйте ще раз")
        #expect(refused.model.canStartOver)
        #expect(refused.log.erasures.isEmpty)

        let broken = Rig()
        broken.link.unlockFailure = .BadKeys
        await broken.model.activated()
        #expect(broken.model.canStartOver)
        broken.model.wipe()
        await broken.model.wiping?.value
        #expect(broken.model.stage == .gone(.wiped))
        broken.model.pairAgain()
        #expect(broken.model.stage == .unpaired)
    }

    @Test func reinstallErasesOldKey() async {
        let rig = Rig(installed: false)
        await rig.model.activated()
        #expect(rig.log.erasures == ["vault.erase", "shelf.eraseMarks", "shelf.eraseCopy", "shelf.eraseDrafts"])
        #expect(rig.model.stage == .unpaired)
        #expect(!rig.log.has("vault.open"))
        #expect(rig.shelf.flags.contains(.installed))
    }

    @Test func emptyDefaultsEraseNothing() async {
        let rig = Rig()
        rig.defaults.removeObject(forKey: "installed")
        rig.vault.openFailure = .cancelled
        await rig.model.activated()
        #expect(rig.model.stage == .locked)
        #expect(rig.log.erasures.isEmpty)
        #expect(rig.vault.keys != nil)
    }

    @Test func unreadableFlagErasesNothing() async {
        let rig = Rig()
        rig.shelf.unreadable = [.installed]
        await rig.model.activated()
        #expect(rig.model.stage == .locked)
        #expect(rig.model.note == "Не вийшло прочитати дані апки. Спробуйте ще раз")
        #expect(!rig.model.busy)
        await rig.model.unlock()
        #expect(!rig.log.has("vault.open"))
        #expect(rig.log.erasures.isEmpty)
        rig.shelf.unreadable = []
        await rig.model.unlock()
        #expect(rig.model.stage == .open)
        #expect(rig.log.erasures.isEmpty)

        // Те саме саме собою на наступному поверненні.
        let back = Rig()
        back.shelf.unreadable = [.installed]
        await back.model.activated()
        back.shelf.unreadable = []
        await back.model.activated()
        #expect(back.model.stage == .open)
    }

    @Test(arguments: [Flag.installed, .unanswered])
    func noFlagNoPairing(_ flag: Flag) async {
        let rig = await Rig.unpaired()
        rig.shelf.flags = []
        rig.shelf.unsettable = [flag]
        await rig.model.scanned("qr")
        #expect(!rig.log.has("vault.save"))
        #expect(rig.vault.keys == nil)
        #expect(rig.model.stage == .unpaired)
        #expect(rig.model.note == "Не вийшло. Натисніть на Mac „Показати код“ ще раз")
    }

    @Test func silentKeychainStillAsks() async {
        let rig = Rig()
        rig.shelf.flags = [.installed, .unanswered]
        rig.vault.silent = true
        await rig.model.activated()
        #expect(rig.model.stage == .confirm)
        #expect(!rig.log.has("vault.open"))
    }

    @Test func unreadableAnswerKeepsKeyClosed() async {
        let rig = Rig()
        rig.shelf.unreadable = [.unanswered]
        await rig.model.activated()
        #expect(rig.model.stage == .locked)
        #expect(rig.model.note == "Ключ не відкрився. Спробуйте ще раз")
        #expect(!rig.log.has("vault.open"))
        #expect(rig.log.erasures.isEmpty)
    }

    @Test func lockClosesTheRequest() async {
        let rig = Rig()
        let gate = Gate()
        rig.phone.fetchGate = gate
        let start = Task { await rig.model.activated() }
        await rig.log.wait("phone.fetch")
        rig.model.lock()
        #expect(rig.log.has("phone.close"))
        gate.open()
        await start.value
    }

    @Test func wipeClosesTheRequest() async throws {
        let rig = await Rig.opened()
        rig.model.wipe()
        await rig.model.wiping?.value
        let closed = try #require(rig.log.entries.firstIndex(of: "phone.close"))
        let erased = try #require(rig.log.entries.firstIndex(of: "vault.erase"))
        #expect(closed < erased)
    }

    @Test func failedPairingLeavesNoKey() async {
        let rig = await Rig.unpaired()
        rig.link.failureAfterStore = .Unreachable(why: "обрив")
        await rig.model.scanned("qr")
        #expect(rig.vault.keys == nil)
        #expect(rig.shelf.marks == nil)
        #expect(!rig.shelf.flags.contains(.unanswered))
        #expect(rig.model.stage == .unpaired)
        #expect(rig.model.note == "Не вийшло. Натисніть на Mac „Показати код“ ще раз")
        #expect(!rig.model.busy)
    }

    @Test func stuckKeyAfterFailedPairingIsReported() async {
        let rig = await Rig.unpaired()
        rig.link.failureAfterStore = .Unreachable(why: "обрив")
        rig.vault.eraseFails = true
        await rig.model.scanned("qr")
        #expect(rig.model.wipeState == .failed)
        #expect(rig.model.stage == .gone(.wiped))
        #expect(!rig.shelf.flags.contains(.installed))
        rig.vault.eraseFails = false
        rig.model.retryWipe()
        await rig.model.wiping?.value
        #expect(rig.model.stage == .unpaired)
        #expect(rig.vault.keys == nil)
    }

    @Test func silentKeychainErasesNothing() async {
        let rig = Rig()
        rig.vault.silent = true
        rig.shelf.readFails = true
        rig.vault.openFailure = .os(-25308)
        await rig.model.activated()
        #expect(rig.model.stage == .locked)
        #expect(rig.log.erasures.isEmpty)
    }

    @Test func noOnConfirmErasesKey() async {
        let rig = await Rig.unpaired()
        await rig.model.scanned("qr")
        #expect(rig.model.stage == .confirm)
        #expect(rig.vault.keys != nil)
        #expect(rig.shelf.marks?.savedAt == 0)
        await rig.model.confirmed(false)
        #expect(rig.vault.keys == nil)
        #expect(rig.shelf.marks == nil)
        #expect(rig.model.stage == .unpaired)
        #expect(!rig.log.has("vault.open"))
    }

    @Test func killedOnConfirmAsksAgain() async {
        let rig = await Rig.unpaired()
        await rig.model.scanned("qr")
        #expect(rig.model.stage == .confirm)
        let next = rig.relaunched()
        await next.activated()
        #expect(next.stage == .confirm)
        #expect(!rig.log.has("vault.open"))
        await next.confirmed(true)
        #expect(next.stage == .open)
        // Відповідь дано: наступний запуск уже не питає.
        let later = rig.relaunched()
        await later.activated()
        #expect(later.stage == .open)
    }

    @Test func yesOnConfirmAsksForFace() async {
        let rig = await Rig.unpaired()
        await rig.model.scanned("qr")
        await rig.model.confirmed(true)
        #expect(rig.log.has("vault.open"))
        #expect(rig.model.stage == .open)
    }

    @Test func refusedStoreSaysWhy() async {
        let rig = await Rig.unpaired()
        rig.vault.saveFailure = .unguarded
        await rig.model.scanned("qr")
        #expect(rig.model.stage == .unpaired)
        #expect(rig.model.note == "iPhone не захистив ключ Face ID, підключення скасовано")
        #expect(!rig.log.has("shelf.write"))
    }

    @Test func screenStaysOnWhilePairing() async {
        let rig = await Rig.unpaired()
        let gate = Gate()
        rig.link.pairGate = gate
        let pairing = Task { await rig.model.scanned("qr") }
        await rig.log.wait("link.pair")
        #expect(rig.log.entries.last { $0.hasPrefix("awake") } == "awake true")
        gate.open()
        await pairing.value
        #expect(rig.log.entries.last { $0.hasPrefix("awake") } == "awake false")
    }

    @Test func pairingLostInBackgroundSaysSo() async {
        let rig = await Rig.unpaired()
        let gate = Gate()
        rig.link.pairGate = gate
        rig.link.pairFailure = .Unreachable(why: "з'єднання обірвалося")
        let pairing = Task { await rig.model.scanned("qr") }
        await rig.log.wait("link.pair")
        rig.model.lock()
        gate.open()
        await pairing.value
        #expect(rig.model.stage == .unpaired)
        #expect(rig.model.note == "Mac недоступний: з'єднання обірвалося. Перевірте Tailscale й натисніть на Mac „Показати код“ ще раз")

        // Пережило фон — не губиться мовчки.
        let survived = await Rig.unpaired()
        let second = Gate()
        survived.link.pairGate = second
        let again = Task { await survived.model.scanned("qr") }
        await survived.log.wait("link.pair")
        survived.model.lock()
        second.open()
        await again.value
        #expect(survived.model.stage == .confirm)
    }

    @Test func marksFailureDropsCopy() async {
        let rig = await Rig.opened()
        rig.shelf.writeFails = true
        await rig.model.refresh()
        #expect(rig.shelf.copy == nil)
        #expect(rig.log.entries.last == "shelf.eraseCopy")
        #expect(rig.model.note == "Копію не записано")
    }

    @Test func lostKeyAsksToPairAgain() async {
        let rig = Rig()
        rig.vault.openFailure = .notFound
        await rig.model.activated()
        #expect(rig.model.stage == .gone(.keyLost))
        #expect(rig.log.erasures.isEmpty)
        rig.model.pairAgain()
        #expect(rig.model.stage == .unpaired)

        // Те саме, коли ключа немає вже на запуску.
        let gone = Rig()
        gone.vault.keys = nil
        await gone.model.activated()
        #expect(gone.model.stage == .gone(.keyLost))
        #expect(!gone.log.has("vault.open"))
    }

    @Test func failedWipeIsNotReportedAsDone() async {
        let rig = await Rig.opened()
        rig.vault.eraseFails = true
        rig.model.wipe()
        await rig.model.wiping?.value
        #expect(rig.model.wipeState == .failed)
        #expect(rig.shelf.copy == nil)
        #expect(!GoneScreen.title(.wiped, rig.model.wipeState).contains("стерто"))
        #expect(!rig.shelf.flags.contains(.installed))
        rig.model.pairAgain()
        #expect(rig.model.stage == .gone(.wiped))
        rig.vault.eraseFails = false
        rig.model.retryWipe()
        await rig.model.wiping?.value
        #expect(rig.model.wipeState == .idle)
        #expect(GoneScreen.title(.wiped, .idle) == "Дані стерто")
    }

    @Test func secondTapStartsNothing() async {
        let rig = Rig()
        let gate = AsyncGate()
        rig.vault.openGate = gate
        let first = Task { await rig.model.activated() }
        await rig.log.wait("vault.open")
        await rig.model.unlock()
        #expect(rig.log.count("vault.open") == 1)
        gate.open()
        await first.value

        let fetch = Gate()
        rig.phone.fetchGate = fetch
        let refresh = Task { await rig.model.refresh() }
        while rig.log.count("phone.fetch") < 2, !Task.isCancelled { await Task.yield() }
        await rig.model.refresh()
        #expect(rig.log.count("phone.fetch") == 2)
        fetch.open()
        await refresh.value
    }

    @Test func oldRequestBlocksNewPairing() async {
        let rig = Rig()
        let gate = Gate()
        rig.phone.fetchGate = gate
        let start = Task { await rig.model.activated() }
        await rig.log.wait("phone.fetch")
        rig.model.wipe()
        await rig.model.wiping?.value
        rig.model.pairAgain()
        // Пізнє «відʼєднано» старого запиту стерло б щойно виданий ключ.
        await rig.model.scanned("qr")
        #expect(!rig.log.has("link.pair"))
        gate.open()
        await start.value
        await rig.model.scanned("qr")
        #expect(rig.log.has("link.pair"))
    }

    @Test func wrongPortNeverReachesStore() async {
        let rig = Rig(link: RustMacLink(port: 47614))
        rig.vault.keys = nil
        rig.shelf.marks = nil
        await rig.model.activated()
        let id = String(repeating: "05", count: 16)
        let secret = String(repeating: "0B", count: 32)
        await rig.model.scanned("GROSHI1 \(id) \(secret) 127.0.0.1 47613")
        #expect(rig.model.note == "Цей код від іншої збірки „Грошей“")
        #expect(!rig.log.has("vault.save"))
        await rig.model.scanned("https://example.com")
        #expect(rig.model.note == "Це не код „Грошей“")
    }
}

@MainActor
struct BuildTests {
    /// Порт, що не підставився з налаштувань, відкидав би кожен QR як чужий.
    @Test func builtAppKnowsItsPortAndName() {
        #expect(Bundle.main.bundleIdentifier == "ua.groshi.phone.test")
        #expect(Bundle.main.object(forInfoDictionaryKey: "GroshiPort") as? String == "47614")
        #expect(Bundle.main.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String == "Гроші тест")
    }
}

struct ShelfTests {
    /// Власні теки кожному тесту: стирання чистить тимчасову теку цілком.
    private func shelf(service: String = "ua.groshi.phone.tests") -> (DeviceShelf, URL) {
        let root = URL.temporaryDirectory.appending(path: "shelf-\(UUID().uuidString)", directoryHint: .isDirectory)
        func part(_ name: String) -> URL { root.appending(path: name, directoryHint: .isDirectory) }
        return (DeviceShelf(folder: part("copy"), drafts: part("drafts"), flags: part("flags"), scratch: part("tmp"),
                            service: service), root)
    }

    private func excluded(_ url: URL) throws -> Bool? {
        // Свіжий URL: значення ресурсів кешуються в обʼєкті.
        try URL(filePath: url.path(percentEncoded: false))
            .resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup
    }

    @Test func copyAndFolderAreOutOfBackup() throws {
        let (shelf, root) = shelf()
        defer { try? FileManager.default.removeItem(at: root) }
        for round in 1...2 {
            try shelf.save(Data([UInt8(round)]))
            for url in [shelf.folder, shelf.folder.appending(path: "snapshot.bin")] {
                #expect(try excluded(url) == true)
            }
        }
        #expect(shelf.loadCopy() == Data([2]))
        try shelf.eraseCopy()
        try shelf.eraseCopy()
        #expect(shelf.loadCopy() == nil)
    }

    @Test func eraseCopyLeavesNoLeftovers() throws {
        let (shelf, root) = shelf()
        let files = FileManager.default
        defer { try? files.removeItem(at: root) }
        try shelf.save(Data([1]))
        // Так лежить недописане, коли апку вбили посеред атомарного запису.
        try Data([2]).write(to: shelf.folder.appending(path: "snapshot.bin.sb-0-x"))
        let nested = shelf.scratch.appending(path: "nested", directoryHint: .isDirectory)
        try files.createDirectory(at: nested, withIntermediateDirectories: true)
        try Data([3]).write(to: nested.appending(path: "part"))
        try Data([4]).write(to: shelf.scratch.appending(path: ".hidden"))
        try shelf.eraseCopy()
        #expect(!files.fileExists(atPath: shelf.folder.path(percentEncoded: false)))
        #expect(try files.contentsOfDirectory(atPath: shelf.scratch.path(percentEncoded: false)).isEmpty)
    }

    @Test func draftsOutliveTheCopy() throws {
        let (shelf, root) = shelf()
        let files = FileManager.default
        defer { try? files.removeItem(at: root) }
        #expect(try shelf.loadDrafts().isEmpty)
        try shelf.save(Data([1]))
        try shelf.save(drafts: Data([2]))
        let file = shelf.drafts.appending(path: "drafts.bin")
        #expect(try excluded(shelf.drafts) == true)
        #expect(try excluded(file) == true)
        try shelf.eraseCopy()
        #expect(try shelf.loadDrafts() == Data([2]))
        // Порожнє — це «чернеток немає», а не порожній файл.
        try shelf.save(drafts: Data())
        #expect(!files.fileExists(atPath: file.path(percentEncoded: false)))
        try shelf.eraseDrafts()
        // Не прочиталось — це не «немає»: там могла бути команда без відповіді.
        try files.createDirectory(at: file, withIntermediateDirectories: true)
        #expect(throws: (any Error).self) { try shelf.loadDrafts() }
    }

    @Test func flagsAreRealFilesOutOfBackup() throws {
        let (shelf, root) = shelf()
        let files = FileManager.default
        defer { try? files.removeItem(at: root) }
        #expect(try !shelf.has(.installed))
        try shelf.set(.installed, false)
        try shelf.set(.installed, true)
        try shelf.set(.installed, true)
        #expect(try shelf.has(.installed))
        #expect(try !shelf.has(.unanswered))
        let file = shelf.flags.appending(path: "installed")
        // Це слово `check-files.sh` шукає як контрольне.
        #expect(try Data(contentsOf: file) == Data("installed".utf8))
        #expect(try excluded(shelf.flags) == true)
        #expect(try excluded(file) == true)
        // Копія стирається, ознаки лишаються.
        try shelf.eraseCopy()
        #expect(try shelf.has(.installed))
        try shelf.set(.installed, false)
        #expect(try !shelf.has(.installed))
        // Не прочиталось — це не «немає».
        try files.createDirectory(at: file, withIntermediateDirectories: true)
        #expect(throws: (any Error).self) { try shelf.has(.installed) }
    }

    @Test func marksSurviveKeychain() throws {
        let (shelf, _) = shelf(service: "ua.groshi.phone.tests.\(UUID().uuidString)")
        #expect(try shelf.readMarks() == nil)
        try shelf.write(Marks(contact: 1, savedAt: 2, seen: 3))
        try shelf.write(Marks(contact: 4, savedAt: 5, seen: 6))
        #expect(try shelf.readMarks() == Marks(contact: 4, savedAt: 5, seen: 6))
        try shelf.eraseMarks()
        #expect(try shelf.readMarks() == nil)
    }
}
