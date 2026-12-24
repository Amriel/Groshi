import Foundation
import Testing
@testable import Groshi

/// Спільний журнал викликів. `wait` — без сну: будить сам запис.
final class CallLog: @unchecked Sendable {
    private let lock = NSLock()
    private var items: [String] = []
    private var waiters: [(String, CheckedContinuation<Void, Never>)] = []

    var entries: [String] { lock.withLock { items } }

    func add(_ entry: String) {
        let ready = lock.withLock {
            items.append(entry)
            let ready = waiters.filter { $0.0 == entry }
            waiters.removeAll { $0.0 == entry }
            return ready
        }
        ready.forEach { $0.1.resume() }
    }

    /// Скасування (ліміт часу тесту) теж будить: інакше прогін зависав би.
    func wait(_ entry: String) async {
        await withTaskCancellationHandler {
            await withCheckedContinuation { continuation in
                let there = lock.withLock {
                    if Task.isCancelled || items.contains(entry) { return true }
                    waiters.append((entry, continuation))
                    return false
                }
                if there { continuation.resume() }
            }
        } onCancel: {
            let woken = lock.withLock {
                let woken = waiters.filter { $0.0 == entry }
                waiters.removeAll { $0.0 == entry }
                return woken
            }
            woken.forEach { $0.1.resume() }
        }
    }

    func count(_ entry: String) -> Int { entries.filter { $0 == entry }.count }
    func has(_ entry: String) -> Bool { entries.contains(entry) }
    var erasures: [String] { entries.filter { $0.contains(".erase") } }
}

/// Тримає синхронний виклик Rust, доки тест не відпустить.
final class Gate: @unchecked Sendable {
    private let semaphore = DispatchSemaphore(value: 0)
    // Запобіжник лише на випадок зламаного тесту.
    func pass() { _ = semaphore.wait(timeout: .now() + 30) }
    func open() { semaphore.signal() }
}

/// Те саме для запиту обличчя.
final class AsyncGate: @unchecked Sendable {
    private let lock = NSLock()
    private var opened = false
    private var waiting: CheckedContinuation<Void, Never>?

    func pass() async {
        await withTaskCancellationHandler {
            await withCheckedContinuation { continuation in
                let now = lock.withLock {
                    if opened { return true }
                    waiting = continuation
                    return false
                }
                if now { continuation.resume() }
            }
        } onCancel: {
            open()
        }
    }

    func open() {
        let waiting = lock.withLock {
            opened = true
            defer { self.waiting = nil }
            return self.waiting
        }
        waiting?.resume()
    }
}

struct Boom: Error {}

final class FakeVault: Vault, @unchecked Sendable {
    let log: CallLog
    var keys: Data? = Data([1, 2, 3])
    var silent = false
    var openFailure: VaultError?
    var openGate: AsyncGate?
    var saveFailure: VaultError?
    var eraseFails = false

    init(log: CallLog) { self.log = log }

    func save(_ keys: Data) throws {
        log.add("vault.save")
        if let saveFailure { throw saveFailure }
        self.keys = keys
    }

    func open(reason: String) async throws -> Data {
        log.add("vault.open")
        await openGate?.pass()
        try Task.checkCancellation()
        log.add("vault.read")
        if let openFailure { throw openFailure }
        guard let keys else { throw VaultError.notFound }
        return keys
    }

    func exists() -> Bool? { silent ? nil : keys != nil }

    func erase() throws {
        log.add("vault.erase")
        if eraseFails { throw Boom() }
        keys = nil
    }
}

final class FakeShelf: Shelf, @unchecked Sendable {
    let log: CallLog
    var marks: Marks?
    var copy: Data?
    var readFails = false
    var writeFails = false
    var saveFails = false
    var flags: Set<Flag> = []
    var unreadable: Set<Flag> = []
    var unsettable: Set<Flag> = []
    var drafts = Data()
    var draftsUnreadable = false
    var draftsUnwritable = false

    init(log: CallLog, now: Int64) {
        self.log = log
        marks = Marks(contact: now, savedAt: now, seen: now)
        copy = Data([9])
    }

    func readMarks() throws -> Marks? {
        log.add("shelf.readMarks")
        if readFails { throw Boom() }
        return marks
    }

    func write(_ marks: Marks) throws {
        log.add("shelf.write")
        if writeFails { throw Boom() }
        self.marks = marks
    }

    func eraseMarks() throws {
        log.add("shelf.eraseMarks")
        marks = nil
    }

    // Без «.erase» у назві: `erasures` звіряється точним списком.
    func has(_ flag: Flag) throws -> Bool {
        log.add("shelf.has \(flag.rawValue)")
        if unreadable.contains(flag) { throw Boom() }
        return flags.contains(flag)
    }

    func set(_ flag: Flag, _ on: Bool) throws {
        log.add("shelf.set \(flag.rawValue) \(on)")
        if on, unsettable.contains(flag) { throw Boom() }
        if on { flags.insert(flag) } else { flags.remove(flag) }
    }

    func loadCopy() -> Data? { copy }

    func save(_ copy: Data) throws {
        log.add("shelf.save")
        if saveFails { throw Boom() }
        self.copy = copy
    }

    func eraseCopy() throws {
        log.add("shelf.eraseCopy")
        copy = nil
    }

    func loadDrafts() throws -> Data {
        if draftsUnreadable { throw Boom() }
        return drafts
    }

    func save(drafts: Data) throws {
        log.add("shelf.saveDrafts")
        if draftsUnwritable { throw Boom() }
        self.drafts = drafts
    }

    func eraseDrafts() throws {
        log.add("shelf.eraseDrafts")
        drafts = Data()
        draftsUnreadable = false
    }
}

final class FakePhone: PhoneProtocol, @unchecked Sendable {
    let log: CallLog
    let copy = demoLedger(name: "live")!
    var fresh = demoLedger(name: "live")!
    var fetchFailure: Error?
    var fetchGate: Gate?
    var copyFailure: PhoneError?
    /// Справжній міст із фальшивим Mac у памʼяті: чернетки, команди й відповіді.
    var mac: Phone?
    var sendGate: Gate?
    /// Чим відповість Порадник без `mac`: стани й кінець, по одному на виклик.
    var answers: [(lives: [Live], end: Answered)] = []
    var answerGate: Gate?
    /// Питання так, як вони пішли на Mac.
    private(set) var heard: [Asked] = []
    var stops = true

    init(log: CallLog) { self.log = log }

    func ask(asked: Asked, events: any AnswerEvents) -> Answered {
        log.add("phone.ask")
        heard.append(asked)
        return mac?.ask(asked: asked, events: events) ?? play(events)
    }

    func follow(id: String, events: any AnswerEvents) -> Answered {
        log.add("phone.follow")
        return mac?.follow(id: id, events: events) ?? play(events)
    }

    func stopAsk(id: String) -> Bool {
        log.add("phone.stopAsk")
        return mac?.stopAsk(id: id) ?? stops
    }

    private func play(_ events: any AnswerEvents) -> Answered {
        let (lives, end) = answers.removeFirst()
        lives.forEach(events.show)
        answerGate?.pass()
        return end
    }

    func drafts(file: Data) throws -> Drafts {
        guard let mac else { return try demoPhone(name: "ok")!.drafts(file: file) }
        return try mac.drafts(file: file)
    }

    func send(drafts: Drafts, request: Request) -> Sent {
        log.add("phone.send")
        sendGate?.pass()
        return mac!.send(drafts: drafts, request: request)
    }

    func fetch() throws -> Fetched {
        log.add("phone.fetch")
        fetchGate?.pass()
        if let fetchFailure { throw fetchFailure }
        if let mac { return try mac.fetch() }
        return Fetched(ledger: fresh, sealed: Data([7]), savedAt: 1_000_500, totalMs: 1)
    }

    func close() { log.add("phone.close") }

    func openCopy(sealed: Data, minSavedAt: Int64) throws -> Ledger {
        log.add("phone.openCopy")
        if let copyFailure { throw copyFailure }
        return copy
    }
}

final class FakeLink: MacLink, @unchecked Sendable {
    let log: CallLog
    let phone: FakePhone
    var unlockFailure: PhoneError?
    var pairFailure: PhoneError?
    var pairGate: Gate?
    /// Обрив уже після того, як ключ записано.
    var failureAfterStore: PhoneError?

    init(log: CallLog) {
        self.log = log
        phone = FakePhone(log: log)
    }

    func pair(qr: String, events: any PairEvents) throws {
        log.add("link.pair")
        pairGate?.pass()
        if let pairFailure { throw pairFailure }
        events.showCode(code: "123456")
        if !events.store(keys: Data([4, 5, 6])) { throw PhoneError.Other(why: "ключі не збережено") }
        if let failureAfterStore { throw failureAfterStore }
    }

    func unlock(keys: Data) throws -> any PhoneProtocol {
        log.add("link.unlock")
        if let unlockFailure { throw unlockFailure }
        return phone
    }
}

final class FakeClock: @unchecked Sendable {
    private let lock = NSLock()
    private let log: CallLog
    private var wallNow: Int64
    private var monoNow: Duration = .zero
    private var sleepers: [(id: Int, deadline: Duration, wake: CheckedContinuation<Void, Error>)] = []
    private var nextID = 0

    init(log: CallLog, now: Int64) {
        self.log = log
        wallNow = now
    }

    var clock: AppClock {
        AppClock(wall: { self.lock.withLock { self.wallNow } },
                 mono: { self.lock.withLock { self.monoNow } },
                 sleep: { try await self.sleep($0) })
    }

    private func sleep(_ length: Duration) async throws {
        let id = lock.withLock { nextID += 1; return nextID }
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
                lock.withLock { sleepers.append((id, monoNow + length, continuation)) }
                if Task.isCancelled { cancel(id) }
                log.add("clock.sleep")
            }
        } onCancel: {
            cancel(id)
        }
    }

    private func cancel(_ id: Int) {
        let woken = lock.withLock {
            let woken = sleepers.filter { $0.id == id }
            sleepers.removeAll { $0.id == id }
            return woken
        }
        woken.forEach { $0.wake.resume(throwing: CancellationError()) }
    }

    /// Час минув, а таймери не спрацювали: так буває, коли апку приспали.
    func pass(_ seconds: Int) {
        lock.withLock { monoNow += .seconds(seconds) }
    }

    func advance(_ seconds: Int) {
        let woken = lock.withLock {
            monoNow += .seconds(seconds)
            let woken = sleepers.filter { $0.deadline <= monoNow }
            sleepers.removeAll { $0.deadline <= monoNow }
            return woken
        }
        woken.forEach { $0.wake.resume() }
    }
}

@MainActor
final class FakeShareWindow: ShareWindow {
    private(set) var shown: [URL] = []
    private(set) var dismissed = 0
    private var closed: (@MainActor () -> Void)?

    func show(_ file: URL, closed: @escaping @MainActor () -> Void) throws -> @MainActor () -> Void {
        shown.append(file)
        self.closed = closed
        return { self.dismissed += 1 }
    }

    /// Людина закрила вікно сама.
    func close() { closed?() }
}

@MainActor
final class Rig {
    static let now: Int64 = 1_000_000

    let log = CallLog()
    let vault: FakeVault
    let shelf: FakeShelf
    let link: FakeLink
    let time: FakeClock
    let defaults: UserDefaults
    let model: AppModel
    let window = FakeShareWindow()
    /// Своя тимчасова тека: тести йдуть разом і прибирали б файли один одного.
    let scratch = URL.temporaryDirectory.appending(path: "rig-\(UUID().uuidString)", directoryHint: .isDirectory)
    var phone: FakePhone { link.phone }

    deinit { try? FileManager.default.removeItem(at: scratch) }

    init(installed: Bool = true, link realLink: (any MacLink)? = nil) {
        vault = FakeVault(log: log)
        shelf = FakeShelf(log: log, now: Self.now)
        link = FakeLink(log: log)
        time = FakeClock(log: log, now: Self.now)
        let suite = "groshi-tests-\(UUID().uuidString)"
        defaults = UserDefaults(suiteName: suite)!
        if installed { shelf.flags = [.installed] }
        let log = log
        model = AppModel(vault: vault, shelf: shelf, link: realLink ?? link, defaults: defaults, clock: time.clock,
                         keepAwake: { log.add("awake \($0)") },
                         shareDesk: ShareDesk(root: scratch, window: window))
    }

    /// Апку вбили й відкрили знову: сховища ті самі, стан новий.
    func relaunched() -> AppModel {
        AppModel(vault: vault, shelf: shelf, link: link, defaults: defaults, clock: time.clock, keepAwake: { _ in },
                 shareDesk: ShareDesk(root: scratch, window: window))
    }

    /// Запуск із ключем і вдалим обличчям.
    static func opened() async -> Rig {
        let rig = Rig()
        await rig.model.activated()
        #expect(rig.model.stage == .open)
        return rig
    }

    /// Запуск без ключа: екран підключення.
    static func unpaired() async -> Rig {
        let rig = Rig()
        rig.vault.keys = nil
        rig.shelf.marks = nil
        rig.shelf.copy = nil
        await rig.model.activated()
        #expect(rig.model.stage == .unpaired)
        return rig
    }
}
