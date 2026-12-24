import Foundation
import Observation

/// Чернетки кошторисів, набрані питання й відправлення змін на Mac. Живе від розблокування до замка й
/// єдиний торкається `Drafts`: інакше чиясь правка не потрапила б на диск.
@MainActor @Observable
final class Desk {
    enum Action: Equatable {
        case save(String), status, invoice, paid(String), file(String), restore(String), switchOff(String), undo,
             retry(String)
        /// Знайдена підписка; операції й борги — за їхнім `id`.
        case find(String, mine: Bool), tag(String), refund(String), delete(String), returned(String), entry(FormKind),
             bank

        /// Операція, якої стосується зміна: «Скасувати» стоїть лише в її картці.
        var op: String? {
            switch self {
            case .tag(let id), .refund(let id), .delete(let id): id
            case .entry(.opCategory(let id)), .entry(.opNote(let id)), .entry(.opDebt(let id)): id
            default: nil
            }
        }
    }

    struct Notice: Equatable {
        let text: Phrase
        let good: Bool
    }

    /// Те, що стіл просить в апки: диск, мережу й новий знімок.
    struct Host {
        /// Записати файл чернеток, по черзі з рештою диска.
        var write: @MainActor (Data) async -> Bool
        /// Те саме перед замком: чекати вже ніколи.
        var writeNow: @MainActor (Data) -> Void
        /// `nil` — апку вже замкнули.
        var send: @MainActor (Drafts, Request) async -> Sent?
        /// `false` — свіжого знімка не вийшло.
        var refresh: @MainActor () async -> Bool
        /// Mac дав проєктові інший ключ (новий отримав номер).
        var moved: @MainActor (_ old: String, _ new: String) -> Void
        var revoked: @MainActor () -> Void
        var sleep: @Sendable (Duration) async throws -> Void
    }

    /// Росте з кожною зміною чернеток: `Drafts` живе в Rust, і SwiftUI сам її не помітив би.
    private(set) var version = 0
    private(set) var action: Action?
    /// Остання відправлена: на картці з двома діями `notice` сам не каже, котрої він стосується.
    private(set) var last: Action?
    private(set) var notice: Notice?
    /// Mac уже записав, а новий знімок ще їде: показуємо те, що було на екрані. Інакше
    /// на секунду зʼявилася б стара ціна.
    private var held: (key: String, view: EstimateView)?
    /// Форма, що саме летить на Mac. Міст після «Готово» набране вже забув, а новий знімок ще
    /// їде: без копії шторка на очах спорожніла б.
    private var flying: FormView?

    @ObservationIgnored private let drafts: Drafts
    @ObservationIgnored private let host: Host
    @ObservationIgnored private var pause: Task<Void, Never>?
    @ObservationIgnored private var dirty = false
    @ObservationIgnored private var closed = false

    init(drafts: Drafts, host: Host) {
        self.drafts = drafts
        self.host = host
    }

    // MARK: - Читання

    func estimate(_ ledger: Ledger, _ key: String, now: Int64) -> EstimateView? {
        _ = version
        if let held, held.key == key { return held.view }
        return drafts.estimate(ledger: ledger, key: key, now: now)
    }

    func projects(_ ledger: Ledger, _ filter: ProjectFilter) -> Projects {
        _ = version
        return ledger.projects(filter: filter, drafts: drafts)
    }

    func unconfirmed(_ ledger: Ledger) -> [PendingRow] {
        _ = version
        return drafts.unconfirmed(ledger: ledger)
    }

    func undo(_ ledger: Ledger) -> UndoView? {
        _ = version
        return drafts.undo(ledger: ledger)
    }

    /// Поки їде знімок зі збереженим, поля цього кошторису стоять: правка лягла б на
    /// стару версію, і Mac її відхилив би.
    func settling(_ key: String) -> Bool {
        held?.key == key
    }

    /// Форма зміни: поля, помилки й готовність рахує міст. `nil` — міняти вже нічого.
    func entry(_ ledger: Ledger, _ kind: FormKind, now: Int64) -> FormView? {
        _ = version
        if action == .entry(kind), let flying { return flying }
        return drafts.form(ledger: ledger, kind: kind, now: now)
    }

    // MARK: - Правки

    /// Усі зміни чернеток — звідси: змінене саме йде на диск. Відмову показує `notice`.
    @discardableResult
    func edit<T>(_ key: String? = nil, _ work: (Drafts) throws -> T) -> T? {
        guard !closed else { return nil }
        if let key, settling(key) { return nil }
        do {
            let result = try work(drafts)
            if notice != nil { notice = nil }
            touch()
            return result
        } catch {
            refuse(error)
            return nil
        }
    }

    /// Вікно рахунку. Після нового знімка його відкривають знову.
    func invoice(_ ledger: Ledger, _ key: String, now: Int64) -> InvoiceForm? {
        guard !closed else { return nil }
        do { return try drafts.invoiceForm(ledger: ledger, key: key, now: now) } catch {
            refuse(error)
            return nil
        }
    }

    /// Набране у вікні рахунку лежить у тих самих чернетках.
    func fill(_ change: () -> InvoiceFormView) {
        guard !closed else { return }
        _ = change()
        if notice != nil { notice = nil }
        touch()
    }

    func dismissNotice() {
        if notice != nil { notice = nil }
    }

    private func touch() {
        version += 1
        dirty = true
        pause?.cancel()
        let sleep = host.sleep
        pause = Task { [weak self] in
            try? await sleep(.milliseconds(500))
            guard !Task.isCancelled else { return }
            await self?.save()
        }
    }

    // MARK: - Питання Порадникові

    func question(_ chat: String?) -> String {
        _ = version
        return drafts.question(chat: chat)
    }

    func setQuestion(_ chat: String?, _ text: String) {
        edit { $0.setQuestion(chat: chat, text: text) }
    }

    /// Чим піде питання; `nil` — вибирати нічого. Сам вибір — через `edit`.
    func pick(_ ledger: Ledger, _ chat: String?) -> PickView? {
        _ = version
        return drafts.pick(ledger: ledger, chat: chat)
    }

    /// Поставлене, кінець якого ще невідомий.
    func asked() -> Asked? {
        closed ? nil : drafts.asked()
    }

    /// `nil` — питання лишилося в полі, а чому — каже `notice`. Після замка теж `nil`: воно вже
    /// у файлі, і нова сесія його підхопить.
    func beginAsk(_ ledger: Ledger, _ chat: String?, _ ready: String?, now: Int64) async -> Asked? {
        let asked = edit { drafts in
            guard let ready else { return try drafts.beginAsk(ledger: ledger, chat: chat, now: now) }
            let typed = drafts.question(chat: chat)
            defer { drafts.setQuestion(chat: chat, text: typed) }
            drafts.setQuestion(chat: chat, text: ready)
            return try drafts.beginAsk(ledger: ledger, chat: chat, now: now)
        }
        guard let asked else { return nil }
        let written = await save()
        guard !closed else { return nil }
        if written { return asked }
        edit { $0.endAsk(id: asked.id, end: .refused(why: "")) }
        tell("Не записалося на телефон, тому на Mac не відправлено")
        return nil
    }

    func resumeAsk(_ id: String, now: Int64) async -> Asked? {
        let asked = edit { $0.resumeAsk(id: id, now: now) } ?? nil
        await save()
        return closed ? nil : asked
    }

    func endAsk(_ id: String, _ end: Answered) async {
        edit { $0.endAsk(id: id, end: end) }
        await save()
    }

    // MARK: - На Mac

    @discardableResult
    func save(_ ledger: Ledger, _ key: String, now: Int64) async -> Sent? {
        let shown = estimate(ledger, key, now: now)
        return await send(.save(key), shown: shown) { try $0.prepareSave(ledger: ledger, key: key) }
    }

    /// Чи лишилося у формі набране, якого Mac ще не бачив.
    func waits(_ ledger: Ledger, _ kind: FormKind, now: Int64) -> Bool {
        entry(ledger, kind, now: now)?.typed == true
    }

    /// Те саме для форми з полями.
    @discardableResult
    func submit(_ ledger: Ledger, _ kind: FormKind, now: Int64) async -> Sent? {
        guard action == nil else { return nil }
        flying = entry(ledger, kind, now: now)
        defer { flying = nil }
        return await send(.entry(kind)) { try $0.prepareForm(ledger: ledger, kind: kind, now: now) }
    }

    /// Команда спершу лягає у файл і лише тоді йде в мережу: після збою телефон інакше не
    /// знав би, що щось просив, і людина виставила б другий рахунок.
    @discardableResult
    func send(_ next: Action, shown: EstimateView? = nil, _ prepare: (Drafts) throws -> Outgoing) async -> Sent? {
        guard !closed, action == nil else { return nil }
        (action, last) = (next, next)
        defer { action = nil }
        notice = nil
        let out: Outgoing
        do { out = try prepare(drafts) } catch {
            refuse(error)
            return nil
        }
        pause?.cancel()
        dirty = false
        version += 1
        guard await host.write(out.sealed) else {
            // Команда вже стоїть у памʼяті: хай потрапить у файл із наступним записом.
            dirty = true
            guard !closed else { return nil }
            tell("Не записалося на телефон, тому на Mac не відправлено")
            return nil
        }
        guard !closed, let sent = await host.send(drafts, out.request) else { return nil }
        // Відʼєднання чинне, навіть якщо апку тим часом замкнули.
        if sent.kind == .revoked {
            host.revoked()
            return nil
        }
        // Після замка у файлі лишилося «невідомо», і повтор це зʼясує. Нова сесія могла
        // правити далі, тож старих байтів туди не пишемо.
        guard !closed else { return nil }
        if case .save(let key) = next, sent.kind == .done {
            let new = sent.project ?? key
            // Правили далі, поки летіло, — показувати треба ті правки, а не збережене.
            if let shown, !drafts.hasChanges(key: new) { held = (new, shown) }
            if new != key { host.moved(key, new) }
        }
        dirty = true
        version += 1
        await save()
        guard !closed else { return nil }
        notice = Notice(text: sent.message, good: sent.kind == .done)
        if out.repeatsEarlier, sent.kind == .done, let note = out.note { tell(note) }
        if sent.refresh {
            let fresh = await host.refresh()
            guard !closed else { return nil }
            if !fresh, sent.kind == .done {
                tell("\(sent.message.text). Нові дані ще не прийшли: оновіть пізніше", good: true)
            }
        }
        return sent
    }

    /// Більше не повторювати. Чи дійшла вона, скаже новий знімок.
    func forget(_ handle: String) async {
        guard !closed, action == nil else { return }
        edit { $0.forget(handle: handle) }
        _ = await host.refresh()
    }

    /// Свіжий знімок уже в апці.
    func landed() {
        guard held != nil else { return }
        held = nil
        version += 1
    }

    // MARK: - Замок

    /// Незаписане — на диск, поки ключ ще є.
    func close() {
        guard !closed else { return }
        if dirty, let bytes = try? drafts.sealed() { host.writeNow(bytes) }
        drop()
    }

    /// Стирання: писати вже нічого.
    func drop() {
        closed = true
        pause?.cancel()
        (held, notice) = (nil, nil)
    }

    // MARK: - Нутрощі

    @discardableResult
    private func save() async -> Bool {
        guard !closed else { return false }
        guard dirty else { return true }
        dirty = false
        // Завжди найновіше: поки команда летіла, людина могла правити далі.
        if let bytes = try? drafts.sealed(), await host.write(bytes) { return true }
        dirty = true
        if !closed { tell("Чернетку не записано на телефон") }
        return false
    }

    private func refuse(_ error: Error) {
        if case DraftError.Refused(let why) = error {
            tell(why)
        } else {
            tell("Не вийшло. Спробуйте ще раз")
        }
    }

    func tell(_ text: String, good: Bool = false) {
        notice = Notice(text: Phrase(text: text, hidden: text), good: good)
    }
}
