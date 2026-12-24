import Foundation
import Observation

enum Stage: Equatable {
    case unpaired, pairing(code: String?), confirm, locked, open, gone(Gone)
}

enum Gone: Equatable {
    case revoked, keyLost, wiped
}

enum WipeState: Equatable {
    case idle, running, failed
}

/// Час і сон — вставні, щоб тести не чекали по-справжньому. `mono` іде й уві сні.
struct AppClock: Sendable {
    var wall: @Sendable () -> Int64
    var mono: @Sendable () -> Duration
    var sleep: @Sendable (Duration) async throws -> Void
}

private let idleLimit: Duration = .seconds(10)
/// У вікні «Поділитися» обирають адресата й пишуть листа — 10 с на це замало.
private let sharingIdleLimit: Duration = .seconds(180)
/// «Порадник» пише відповідь хвилинами, тож екран там не гасне. Натомість стільки без дотиків —
/// і апка замикається сама: покинутий телефон інакше лишався б відкритим.
private let readingIdleLimit: Duration = .seconds(180)
/// Десять хвилин: стільки Mac обходить і десяток рахунків.
private let bankPause: Duration = .seconds(30)
private let bankTries = 20
private let themeKey = "theme"
private let hideKey = "hideAtLaunch"
private let currencyKey = "currency"
private let retryPairing = "Не вийшло. Натисніть на Mac „Показати код“ ще раз"
private let keyRefused = "Ключ не відкрився. Спробуйте ще раз"
private let flagUnread = "Не вийшло прочитати дані апки. Спробуйте ще раз"

@MainActor @Observable
final class AppModel {
    var stage: Stage = .locked
    var ledger: Ledger?
    var reach: Reach = .trying
    var note: String?
    var hideSums = false
    var busy = false
    var theme = ThemeChoice.system {
        didSet { defaults.set(theme.rawValue, forKey: themeKey) }
    }
    var hideAtLaunch = false {
        didSet { defaults.set(hideAtLaunch, forKey: hideKey) }
    }
    /// Валюта показу; порожньо — як на Mac. `ledger` уже в ній.
    var currency = "" {
        didSet {
            defaults.set(currency, forKey: currencyKey)
            ledger = ledger?.shownIn(code: currency)
        }
    }
    var sheet: SheetContent?
    /// Сторінка поверх вкладок; замок забуває її разом з даними.
    private(set) var page: Page?
    /// Куди повернути людину після Face ID: замок спрацьовує й тоді, коли вона лише вийшла в
    /// пошту по реквізити клієнта. Живе в памʼяті.
    @ObservationIgnored private var resume: Page?
    /// Чернетки й зміни на Mac; `nil` — замкнено або файл чернеток не відкрився.
    private(set) var desk: Desk?
    /// Питання Порадникові; живе разом із `desk`.
    private(set) var talk: Talk?
    /// Файл пошкоджений: сам він не стирається, бо там могла бути команда без відповіді.
    private(set) var draftsBroken = false
    var sharing = SharingState.idle {
        // Межа бездіяльності залежить від вікна: відлік, що вже йде, починаємо заново.
        didSet {
            guard (oldValue == .open) != (sharing == .open), inactiveSince != nil else { return }
            stopIdle()
            startIdle()
        }
    }
    /// На екрані «Порадник»: ставить `OpenScreen`, замок скидає.
    var reading = false {
        didSet {
            guard oldValue != reading else { return }
            reading ? startReading() : stopReading()
        }
    }
    /// «Зараз» для всіх екранів: настінний час `AppClock`, раз на хвилину.
    private(set) var now: Int64 = 0
    /// Скільки тривало останнє оновлення; показує лише тестова збірка.
    private(set) var fetchMs: UInt64?
    private(set) var wipeState: WipeState = .idle
    /// Замкнений екран пропонує стерти все, коли ключ більше не відкривається.
    private(set) var canStartOver = false
    private(set) var wiping: Task<Void, Never>?
    private(set) var idleTimer: Task<Void, Never>?
    @ObservationIgnored private(set) var readingTimer: Task<Void, Never>?
    @ObservationIgnored private(set) var bankTask: Task<Void, Never>?

    @ObservationIgnored private let vault: any Vault
    @ObservationIgnored private let shelf: any Shelf
    @ObservationIgnored private let link: any MacLink
    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private let clock: AppClock
    @ObservationIgnored private let keepAwake: @MainActor (Bool) -> Void
    /// Keychain і файли — по черзі: стирання не може обігнати запис.
    @ObservationIgnored private let disk = DispatchQueue(label: "groshi.disk", qos: .userInitiated)

    @ObservationIgnored private var phone: (any PhoneProtocol)?
    @ObservationIgnored private var openTask: Task<any PhoneProtocol, Error>?
    /// Росте на кожне замикання й стирання: відповідь зі старим номером зайва.
    @ObservationIgnored private(set) var generation = 0
    @ObservationIgnored let shareDesk: ShareDesk
    @ObservationIgnored var shareTask: Task<Data, Error>?
    @ObservationIgnored private var ready = false
    @ObservationIgnored private var starting = false
    /// Ознаку встановлення прочитано: доти ключ не чіпаємо ні так, ні так.
    @ObservationIgnored private var installKnown = false
    /// Обличчя питаємо саме раз на повернення.
    @ObservationIgnored private var mayAsk = true
    @ObservationIgnored private var away = false
    @ObservationIgnored private var inactiveSince: Duration?
    @ObservationIgnored private var touchedAt: Duration = .zero
    /// Черга до Mac: знімок, узятий посеред зміни, показав би ще старе.
    @ObservationIgnored private var line: Task<Void, Never>?
    /// Запити до Mac, відповіді на які ще не прийшли, зокрема вже покинуті.
    @ObservationIgnored private var inflight = 0
    @ObservationIgnored private var afterWipe: (reason: Gone, then: Stage) = (.wiped, .gone(.wiped))

    init(vault: any Vault, shelf: any Shelf, link: any MacLink, defaults: UserDefaults, clock: AppClock,
         keepAwake: @escaping @MainActor (Bool) -> Void, shareDesk: ShareDesk? = nil)
    {
        self.vault = vault
        self.shelf = shelf
        self.link = link
        self.defaults = defaults
        self.clock = clock
        self.keepAwake = keepAwake
        self.shareDesk = shareDesk ?? ShareDesk()
        self.shareDesk.sweep()
        now = clock.wall()
        loadPreferences()
        hideSums = hideAtLaunch
    }

    func tick() {
        now = clock.wall()
    }

    func open(_ next: Page) {
        guard stage == .open else { return }
        // Відповідь про попередню сторінку тут була б про чуже.
        desk?.dismissNotice()
        (page, resume) = (next, next)
    }

    func closePage() {
        desk?.dismissNotice()
        (page, resume) = (nil, nil)
    }

    /// По колу; без вибору нічого не робить.
    func nextCurrency() {
        guard let ledger else { return }
        let codes = ledger.currencies().map(\.code)
        guard codes.count > 1 else { return }
        let next = codes.firstIndex(of: ledger.shown()).map { ($0 + 1) % codes.count } ?? 0
        currency = codes[next]
    }

    /// Єдине місце, де копія з Rust стає тим, що на екрані.
    private func adopt(_ opened: Ledger) {
        ledger = currency.isEmpty ? opened : opened.shownIn(code: currency)
    }

    /// Тема, валюта й «ховати суми» не секретні. Читаємо ще раз, коли апка вже
    /// активна: до розблокування телефона налаштування бувають порожні.
    private func loadPreferences() {
        if let saved = defaults.string(forKey: themeKey).flatMap(ThemeChoice.init) { theme = saved }
        if defaults.bool(forKey: hideKey) { hideAtLaunch = true }
        if let saved = defaults.string(forKey: currencyKey), saved != currency { currency = saved }
    }

    // MARK: - Підключення

    func scanned(_ qr: String) async {
        guard ready, stage == .unpaired, !busy else { return }
        // Пізнє «відʼєднано» старого запиту стерло б щойно виданий ключ.
        guard inflight == 0 else {
            note = "Ще триває попередній запит. Спробуйте за хвилину"
            return
        }
        busy = true
        note = nil
        sheet = nil
        stage = .pairing(code: nil)
        // Людина дивиться на Mac: згаслий екран обірвав би підключення.
        keepAwake(true)
        let events = pairingEvents()
        let link = link
        let result = await offMain { try link.pair(qr: qr, events: events) }
        keepAwake(false)
        switch result {
        case .success:
            busy = false
            stage = .confirm
        case .failure(let error):
            await pairingFailed(pairingText(events.failure ?? error, reached: events.reached))
        }
    }

    /// Обрив після запису лишив би ключ, про який людину вже не спитають.
    private func pairingFailed(_ text: String) async {
        let vault = vault
        let shelf = shelf
        let gone = await onDisk {
            let gone = vault.exists() == false
            if gone { try? shelf.set(.unanswered, false) }
            return gone
        }
        if gone {
            busy = false
            stage = .unpaired
            note = text
            return
        }
        await startWipe(.wiped, then: .unpaired)?.value
        if wipeState == .idle { note = text }
    }

    func confirmed(_ yes: Bool) async {
        guard stage == .confirm else { return }
        if yes {
            // Не прибралось — `unlock` спитає ще раз.
            try? shelf.set(.unanswered, false)
            stage = .locked
            await unlock()
        } else {
            await startWipe(.wiped, then: .unpaired)?.value
        }
    }

    func pairAgain() {
        guard case .gone = stage, wipeState == .idle else { return }
        note = nil
        stage = .unpaired
    }

    // MARK: - Відкриття й дані

    func unlock() async {
        guard ready, stage == .locked, !busy, !starting else { return }
        if !installKnown {
            let gen = generation
            await start()
            guard gen == generation, installKnown, stage == .locked, !busy else { return }
        }
        busy = true
        note = nil
        canStartOver = false
        mayAsk = false
        let gen = generation
        let shelf = shelf
        // Мовчазний на старті Keychain не має губити питання без відповіді.
        let asked = await onDisk { Result { try shelf.has(.unanswered) } }
        guard gen == generation else { return }
        switch asked {
        case .success(false):
            break
        case .success(true):
            busy = false
            stage = .confirm
            return
        case .failure:
            busy = false
            note = keyRefused
            return
        }
        let marks = await retention()
        guard gen == generation else { return }

        let vault = vault
        let link = link
        let task = Task.detached { () async throws -> any PhoneProtocol in
            var keys = try await vault.open(reason: "Відімкнути ваші гроші")
            // Блок ключів у Swift живе лише до кінця цієї задачі.
            defer { keys.resetBytes(in: keys.startIndex..<keys.endIndex) }
            try Task.checkCancellation()
            return try link.unlock(keys: keys)
        }
        openTask = task
        let opened: any PhoneProtocol
        do {
            opened = try await task.value
        } catch {
            guard gen == generation else { return }
            busy = false
            unlockFailed(error)
            return
        }
        guard gen == generation else { return }
        openTask = nil
        phone = opened
        await openDrafts(opened, gen)
        guard gen == generation else { return }
        reach = .trying
        // Ще до появи екрана: суми не мають блимнути.
        if hideAtLaunch { hideSums = true }
        sheet = nil
        page = resume
        tick()
        stage = .open
        // Питали перед замком: відповідь тим часом пише Mac.
        if let talk { Task { await talk.resume() } }
        // Апку могли вже прибрати з очей, поки тривав запит.
        if away { startIdle() }

        await showCopy(opened, marks, gen)
        guard gen == generation else { return }
        await pull(opened, gen)
        if gen == generation { busy = false }
    }

    func refresh() async {
        guard stage == .open, !busy, let phone else { return }
        busy = true
        note = nil
        let gen = generation
        await pull(phone, gen)
        if gen == generation { busy = false }
    }

    /// Просить Mac піти в банк. Той ходить по рахунку на хвилину, тож апка потім сама
    /// перепитує, доки він не впорається: інакше про кінець дізналися б лише потягнувши екран.
    func askBank() {
        guard let desk, let ledger else { return }
        Task {
            guard await desk.send(.bank, { try $0.prepareBank(ledger: ledger) })?.kind == .done else { return }
            followBank()
        }
    }

    private func followBank() {
        bankTask?.cancel()
        let gen = generation
        let sleep = clock.sleep
        bankTask = Task { [weak self] in
            for _ in 0..<bankTries {
                try? await sleep(bankPause)
                guard !Task.isCancelled, let self, gen == self.generation else { return }
                await self.refresh()
                guard gen == self.generation else { return }
                guard self.ledger?.bank()?.busy == true else {
                    // «Mac почав оновлювати» вже неправда.
                    if self.desk?.last == .bank { self.desk?.dismissNotice() }
                    return
                }
            }
        }
    }

    // MARK: - Чернетки

    private func openDrafts(_ phone: any PhoneProtocol, _ gen: Int) async {
        let shelf = shelf
        let opened = await onDisk { Result { try phone.drafts(file: shelf.loadDrafts()) } }
        guard gen == generation else { return }
        switch opened {
        case .success(let drafts):
            let desk = Desk(drafts: drafts, host: host(phone, gen))
            (self.desk, talk) = (desk, Talk(desk: desk, host: talkHost(phone, gen)))
        case .failure: draftsBroken = true
        }
    }

    /// Лише на пряме прохання: непідтверджена команда зникне разом із файлом.
    func eraseBrokenDrafts() async {
        guard draftsBroken, let phone else { return }
        let gen = generation
        let shelf = shelf
        let erased = await onDisk { Result { try shelf.eraseDrafts() } }
        guard gen == generation else { return }
        guard case .success = erased else {
            note = "Чернетки не стерто"
            return
        }
        draftsBroken = false
        await openDrafts(phone, gen)
    }

    private func host(_ phone: any PhoneProtocol, _ gen: Int) -> Desk.Host {
        Desk.Host(
            write: { [weak self, shelf] bytes in
                guard let self else { return false }
                return await self.onDisk { (try? shelf.save(drafts: bytes)) != nil }
            },
            writeNow: { [disk, shelf] bytes in disk.sync { try? shelf.save(drafts: bytes) } },
            send: { [weak self] drafts, request in
                await self?.queued { phone.send(drafts: drafts, request: request) }
            },
            refresh: { [weak self] in await self?.pullAgain(phone, gen) ?? false },
            moved: { [weak self] old, new in
                if self?.page == .estimate(old) { self?.open(.estimate(new)) }
            },
            revoked: { [weak self] in self?.startWipe(.revoked, then: .gone(.revoked)) },
            sleep: clock.sleep)
    }

    private func talkHost(_ phone: any PhoneProtocol, _ gen: Int) -> Talk.Host {
        Talk.Host(
            ask: { [weak self] asked, events in
                await self?.aside { phone.ask(asked: asked, events: events) } ?? .closed
            },
            follow: { [weak self] id, events in
                await self?.aside { phone.follow(id: id, events: events) } ?? .closed
            },
            stop: { [weak self] id in await self?.aside { phone.stopAsk(id: id) } ?? false },
            refresh: { [weak self] in _ = await self?.pullAgain(phone, gen) },
            named: { [weak self] chat in
                if self?.page == .chat(nil) { self?.open(.chat(chat)) }
            },
            revoked: { [weak self] in self?.startWipe(.revoked, then: .gone(.revoked)) },
            now: clock.wall)
    }

    private func pullAgain(_ phone: any PhoneProtocol, _ gen: Int) async -> Bool {
        guard gen == generation else { return false }
        busy = true
        let fresh = await pull(phone, gen)
        if gen == generation { busy = false }
        return fresh
    }

    // MARK: - Замикання

    func lock(manual: Bool = false) {
        mayAsk = !manual
        stopIdle()
        // Підключення фон не скасовує: інакше воно загубилося б мовчки.
        guard stage == .open || stage == .locked else { return }
        forget()
        busy = false
        note = nil
        stage = .locked
    }

    func resigned() {
        away = true
        if stage == .open { startIdle() }
    }

    /// Синхронно, щоб замкнути раніше, ніж приберуть заставку.
    func lockIfIdle() {
        if let since = inactiveSince, clock.mono() - since >= limit { return lock() }
        // Приспаний таймер сам не спрацював би.
        if reading, untilUntouched() <= .zero { lock() }
    }

    /// Дотик, літера на клавіатурі чи крок VoiceOver.
    func touched() {
        touchedAt = clock.mono()
    }

    func activated() async {
        lockIfIdle()
        stopIdle()
        away = false
        loadPreferences()
        tick()
        guard !starting, wipeState != .running else { return }
        let gen = generation
        if !installKnown {
            await start()
            guard installKnown else { return }
        } else if stage == .open || (stage == .locked && !mayAsk) {
            // Коли обличчя саме не питаємо, строк копії звіряємо тут.
            await retention()
        }
        // Пішли у фон, поки запускалися: обличчя спитаємо вже на поверненні.
        guard gen == generation, stage == .locked, mayAsk else { return }
        await unlock()
    }

    // MARK: - Стирання

    func wipe() {
        startWipe(.wiped, then: .gone(.wiped))
    }

    func retryWipe() {
        guard wipeState == .failed else { return }
        startWipe(afterWipe.reason, then: afterWipe.then)
    }

    // MARK: - Нутрощі

    /// Перший запуск стирає все, що iOS лишила від попереднього встановлення.
    private func start() async {
        starting = true
        defer { starting = false }
        let vault = vault
        let shelf = shelf
        let installed: Bool
        switch await onDisk({ Result { try shelf.has(.installed) } }) {
        case .success(let found):
            installed = found
        case .failure:
            // Не прочиталось — не те саме, що «немає»: нічого не стираємо.
            ready = true
            note = flagUnread
            return
        }
        if !installed {
            ready = true
            await startWipe(.wiped, then: .unpaired)?.value
            return
        }
        let (exists, paired, unanswered) = await onDisk {
            (vault.exists(), ((try? shelf.readMarks()) ?? nil) != nil, (try? shelf.has(.unanswered)) == true)
        }
        ready = true
        installKnown = true
        note = nil
        if exists == true, unanswered {
            stage = .confirm
            return
        }
        // `nil` — Keychain мовчить: нічого не стираємо й не вирішуємо за нього.
        guard exists == false else { return }
        stage = paired ? .gone(.keyLost) : .unpaired
    }

    private func forget() {
        generation += 1
        reading = false
        talk?.close()
        talk = nil
        bankTask?.cancel()
        // До ключів: незаписане ще має куди лягти.
        desk?.close()
        desk = nil
        draftsBroken = false
        line = nil
        endSharing()
        openTask?.cancel()
        openTask = nil
        // Обриваємо й запит, що вже летить: замкнена апка з Mac не говорить.
        phone?.close()
        phone = nil
        ledger = nil
        sheet = nil
        page = nil
        fetchMs = nil
        reach = .trying
        canStartOver = false
    }

    private var limit: Duration { sharing == .open ? sharingIdleLimit : idleLimit }

    private func startIdle() {
        guard inactiveSince == nil else { return }
        inactiveSince = clock.mono()
        let sleep = clock.sleep
        let limit = limit
        idleTimer = Task { [weak self] in
            try? await sleep(limit)
            guard !Task.isCancelled else { return }
            self?.lockIfIdle()
        }
    }

    private func stopIdle() {
        idleTimer?.cancel()
        inactiveSince = nil
    }

    private func startReading() {
        touched()
        keepAwake(true)
        let sleep = clock.sleep
        readingTimer = Task { [weak self] in
            while !Task.isCancelled {
                guard let left = self?.untilUntouched() else { return }
                if left <= .zero {
                    self?.lock()
                    return
                }
                try? await sleep(left)
            }
        }
    }

    private func untilUntouched() -> Duration {
        touchedAt + readingIdleLimit - clock.mono()
    }

    private func stopReading() {
        readingTimer?.cancel()
        readingTimer = nil
        keepAwake(false)
    }

    /// Ставить у чергу ще до першої паузи, тож порядок завдань — порядок викликів.
    private func onDisk<T: Sendable>(_ work: @escaping @Sendable () -> T) async -> T {
        await withCheckedContinuation { continuation in
            disk.async { continuation.resume(returning: work()) }
        }
    }

    /// Прострочена копія стирається ще до запиту Face ID. Повертає позначки лише
    /// тоді, коли копію можна показувати.
    @discardableResult
    private func retention() async -> Marks? {
        let shelf = shelf
        let now = clock.wall()
        let (marks, failure) = await onDisk { () -> (Marks?, String?) in
            // Keychain не відповів — нічого не чіпаємо.
            let stored: Marks?
            do { stored = try shelf.readMarks() } catch { return (nil, nil) }
            let verdict = checkMarks(marks: stored, now: now)
            if verdict.eraseCopy {
                do { try shelf.eraseCopy() } catch { return (nil, "Прострочену копію не стерто") }
                // Позначок просто немає — збій Keychain, а не строк: набране лишається.
                if stored != nil {
                    do { try shelf.eraseDrafts() } catch { return (nil, "Прострочені чернетки не стерто") }
                }
            }
            if let updated = verdict.marks {
                do { try shelf.write(updated) } catch { return (nil, nil) }
            }
            return (verdict.eraseCopy ? nil : verdict.marks, nil)
        }
        if let failure { note = failure }
        return marks
    }

    private func showCopy(_ phone: any PhoneProtocol, _ marks: Marks?, _ gen: Int) async {
        guard let marks else { return }
        let shelf = shelf
        guard let sealed = await onDisk({ shelf.loadCopy() }) else { return }
        // Пошкоджена, стара чи з новішої версії копія — просто немає копії.
        let copy = await offMain { try phone.openCopy(sealed: sealed, minSavedAt: marks.savedAt) }
        guard gen == generation, case .success(let opened) = copy else { return }
        adopt(opened)
    }

    /// Знімки й зміни — по одному; решта чекає своєї черги.
    private func queued<T: Sendable>(_ work: @escaping @Sendable () -> T) async -> T {
        let before = line
        let mine = Task { () -> T in
            await before?.value
            return await aside(work)
        }
        line = Task { _ = await mine.value }
        return await mine.value
    }

    /// Поза чергою: Порадник відповідає хвилинами, а знімок і зміни стільки не чекають.
    private func aside<T: Sendable>(_ work: @escaping @Sendable () -> T) async -> T {
        inflight += 1
        defer { inflight -= 1 }
        return await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async { continuation.resume(returning: work()) }
        }
    }

    /// `true` — прийшов новий знімок.
    @discardableResult
    private func pull(_ phone: any PhoneProtocol, _ gen: Int) async -> Bool {
        reach = .trying
        let answered = talk?.answered
        let result = await queued { Result { try phone.fetch() } }
        // Відʼєднання чинне, навіть якщо апку тим часом замкнули.
        if case .failure(let error) = result, error as? PhoneError == .Revoked {
            await startWipe(.revoked, then: .gone(.revoked))?.value
            return false
        }
        guard gen == generation else { return false }
        switch result {
        case .failure(let error):
            (reach, note) = fetchFailed(error)
            return false
        case .success(let got):
            let warning = await keep(got)
            guard gen == generation else { return false }
            tick()
            fetchMs = got.totalMs
            adopt(got.ledger)
            desk?.landed()
            talk?.landed(answered)
            reach = .ok
            note = warning
            return true
        }
    }

    /// Спершу копія, потім позначки: навпаки стара копія стала б «підміненою».
    private func keep(_ got: Fetched) async -> String? {
        let shelf = shelf
        let now = clock.wall()
        let sealed = got.sealed
        let newer = got.savedAt
        return await onDisk { () -> String? in
            var warning: String?
            var savedAt: Int64?
            do {
                try shelf.save(sealed)
                savedAt = newer
            } catch {
                warning = "Копію не записано"
                savedAt = ((try? shelf.readMarks()) ?? nil)?.savedAt
            }
            guard let savedAt else { return warning }
            do {
                try shelf.write(marksAfterContact(savedAt: savedAt, now: now))
            } catch {
                // Копія без позначок віку не має права лежати.
                do { try shelf.eraseCopy() } catch { return "Копію не стерто" }
                warning = "Копію не записано"
            }
            return warning
        }
    }

    /// Спершу ключ, потім позначки й копія. Одна невдача не спиняє решту.
    @discardableResult
    private func startWipe(_ reason: Gone, then: Stage) -> Task<Void, Never>? {
        guard wipeState != .running else { return wiping }
        desk?.drop()
        forget()
        resume = nil
        stopIdle()
        busy = true
        note = nil
        wipeState = .running
        afterWipe = (reason, then)
        stage = .gone(reason)
        let vault = vault
        let shelf = shelf
        installKnown = true
        // Не дійдемо кінця (збій, вбита апка) — наступний запуск стере знову.
        try? shelf.set(.installed, false)
        try? shelf.set(.unanswered, false)
        let task = Task {
            let done = await self.onDisk { () -> Bool in
                var done = true
                do { try vault.erase() } catch { done = false }
                do { try shelf.eraseMarks() } catch { done = false }
                do { try shelf.eraseCopy() } catch { done = false }
                do { try shelf.eraseDrafts() } catch { done = false }
                done = done && vault.exists() == false && shelf.loadCopy() == nil
                    && (try? shelf.loadDrafts())?.isEmpty == true
                // Не поставилась — стерте все одно стерте; підключення без неї не пройде.
                if done { try? shelf.set(.installed, true) }
                return done
            }
            self.busy = false
            if done {
                self.wipeState = .idle
                self.stage = then
            } else {
                self.wipeState = .failed
            }
        }
        wiping = task
        return task
    }

    private func pairingEvents() -> PairingEvents {
        let vault = vault
        let shelf = shelf
        let disk = disk
        let wall = clock.wall
        return PairingEvents(
            save: { keys in
                try disk.sync {
                    // Ключ без ознаки встановлення наступний запуск стер би, а без
                    // ознаки питання прийняв би без згоди людини.
                    if try !shelf.has(.installed) { try shelf.set(.installed, true) }
                    try shelf.eraseCopy()
                    // Старий ключ їх шифрував, новий не відкриє.
                    try shelf.eraseDrafts()
                    try shelf.set(.unanswered, true)
                    try vault.save(keys)
                    do {
                        try shelf.write(marksAfterContact(savedAt: 0, now: wall()))
                    } catch {
                        try? vault.erase()
                        throw error
                    }
                }
            },
            onCode: { [weak self] code in
                Task { @MainActor in
                    guard let self, case .pairing = self.stage else { return }
                    self.stage = .pairing(code: code)
                }
            })
    }

    /// `reached` — цифри вже показано, тобто з Mac поговорили.
    private func pairingText(_ error: Error, reached: Bool) -> String {
        switch error {
        case PhoneError.BadQr: "Це не код „Грошей“"
        case PhoneError.WrongBuild: "Цей код від іншої збірки „Грошей“"
        case PhoneError.NeedUpdate: "Оновіть „Гроші“ на телефоні"
        // Без причини людина показувала б код знову й знову, хоча порт закрило
        // правило Tailscale.
        case PhoneError.Unreachable(let why) where !reached:
            "Mac недоступний: \(why). Перевірте Tailscale й натисніть на Mac „Показати код“ ще раз"
        case VaultError.unguarded: "iPhone не захистив ключ Face ID, підключення скасовано"
        default: retryPairing
        }
    }

    private func unlockFailed(_ error: Error) {
        switch error {
        case VaultError.cancelled, is CancellationError:
            break
        case VaultError.face(.biometryLockout):
            note = "Face ID заблоковано. Замкніть iPhone і відкрийте його код-паролем"
        case VaultError.face(.biometryNotEnrolled):
            note = "На iPhone не налаштовано Face ID"
        case VaultError.face(.passcodeNotSet):
            note = "На iPhone немає код-пароля"
        case VaultError.face(.biometryNotAvailable):
            note = "Дозвольте „Грошам“ Face ID у Параметрах"
        case VaultError.face:
            note = "Обличчя не впізнано"
        case VaultError.notFound:
            forget()
            stage = .gone(.keyLost)
        case PhoneError.BadKeys:
            note = "Ключ пошкоджений"
            canStartOver = true
        default:
            note = keyRefused
            canStartOver = true
        }
    }

    private func fetchFailed(_ error: Error) -> (Reach, String) {
        switch error {
        case PhoneError.Unreachable: (.offline, "Mac не відповідає")
        case PhoneError.NotReady: (.ok, "Mac ще збирає дані")
        case PhoneError.NeedUpdate: (.ok, "Оновіть „Гроші“ на телефоні")
        case PhoneError.Denied: (.ok, "Mac відмовив")
        case PhoneError.Other(let why): (.offline, why)
        default: (.offline, "Не вдалося оновити")
        }
    }
}
