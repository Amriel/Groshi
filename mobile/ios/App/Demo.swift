#if targetEnvironment(simulator)
import SwiftUI

/// Показ екрана на штучних даних за аргументами запуску (`shots.sh`).
struct Demo {
    var data = "live"
    var screen = "home"
    var theme = ThemeChoice.system
    var month = 0
    var now: Int64?
    var scrollEnd = false
    var hidden = false
    var offline = false
    var query = ""
    var filter = OpFilter.all
    var sheet: String?
    var focus = false
    var period: Period?
    var cat: String?
    var sub: String?
    var merchant: String?
    var open: String?
    var at: String?
    var sort: OpSort?
    var pick: Int?
    /// Фальшивий Mac у памʼяті: справжні замок, чернетки й відправлення (`demoPhone`).
    var mac: String?
    /// «estimate:<ключ>» чи «invoice:<ключ>».
    var page: Page?
    var part: BillsPart?
    var pays: PaysPart?
    var payMonth: String?
    var coins = false
    var idle = false
    var value = false
    var window: PortWindow?
    var choice = 0
    /// Після відкриття кошторису: `edit` — змінити ставку, `save` — змінити й зберегти.
    /// Для розмови: `typed` — набрати питання, `ask` — поставити, `answered` — дочекатися кінця.
    var act: String?
    /// HTML рахунку для показу вікна «Поділитися»; шлях — від теки даних апки.
    var share: String?

    /// Мить знімка з `demo.json`.
    private static let madeAt: Int64 = 1_797_923_640

    private static let filters: [String: OpFilter] = ["all": .all, "out": .out, "in": .in, "hold": .hold]

    private static let sorts: [String: OpSort] = [
        "date": .date, "amount": .amount, "merchant": .merchant, "category": .category,
    ]

    private static let periods: [String: Period] = [
        "three": .three, "half": .half, "year": .year, "all": .all,
        "custom": .custom(from: "2026-12-03", to: "2026-12-17"),
    ]

    private static let windows: [String: PortWindow] = [
        "day": .day, "month": .month, "quarter": .quarter, "half": .half, "ytd": .thisYear, "year": .year,
        "all": .all,
    ]

    private static let pages: [String: PortPage] = [
        "divs": .divs, "split": .split, "goal": .goal, "taxes": .taxes, "watch": .watch,
    ]

    static let current: Demo? = parse(Array(ProcessInfo.processInfo.arguments.dropFirst()))

    static func parse(_ arguments: [String]) -> Demo? {
        guard ["-demo", "-screen", "-mac"].contains(where: arguments.contains) else { return nil }
        var demo = Demo()
        var rest = arguments[...]
        while let flag = rest.popFirst() {
            switch flag {
            case "-scroll": demo.scrollEnd = rest.popFirst() == "end"
            case "-hidden": demo.hidden = true
            case "-offline": demo.offline = true
            case "-query": demo.query = rest.popFirst() ?? ""
            case "-filter": demo.filter = filters[rest.popFirst() ?? ""] ?? .all
            case "-sheet": demo.sheet = rest.popFirst()
            case "-focus": demo.focus = true
            case "-period": demo.period = periods[rest.popFirst() ?? ""]
            case "-cat": demo.cat = rest.popFirst()
            case "-sub": demo.sub = rest.popFirst()
            case "-merchant": demo.merchant = rest.popFirst()
            case "-mac": demo.mac = rest.popFirst()
            case "-act": demo.act = rest.popFirst()
            case "-part":
                let name = rest.popFirst() ?? ""
                (demo.part, demo.pays) = (BillsPart(rawValue: name), PaysPart(rawValue: name))
            case "-coins": demo.coins = true
            case "-idle": demo.idle = true
            case "-value": demo.value = true
            case "-window": demo.window = windows[rest.popFirst() ?? ""]
            case "-choice": demo.choice = rest.popFirst().flatMap { Int($0) } ?? 0
            case "-payMonth": demo.payMonth = rest.popFirst()
            case "-page": demo.page = page(rest.popFirst() ?? "")
            case "-open": demo.open = rest.popFirst()
            case "-at": demo.at = rest.popFirst()
            case "-sort": demo.sort = sorts[rest.popFirst() ?? ""]
            case "-pick": demo.pick = rest.popFirst().flatMap { Int($0) }
            case "-share": demo.share = rest.popFirst()
            case "-demo": demo.data = rest.popFirst() ?? demo.data
            case "-screen": demo.screen = rest.popFirst() ?? demo.screen
            case "-theme": demo.theme = rest.popFirst().flatMap(ThemeChoice.init) ?? .system
            case "-month": demo.month = rest.popFirst().flatMap { Int($0) } ?? 0
            case "-now": demo.now = rest.popFirst().flatMap { Int64($0) }
            default: break
            }
        }
        return demo
    }

    static func page(_ text: String) -> Page? {
        if text == "fop" { return .fop }
        if text == "chat" { return .chat(nil) }
        let parts = text.split(separator: ":", maxSplits: 1).map(String.init)
        guard parts.count == 2 else { return nil }
        switch parts[0] {
        case "invoice": return .invoice(parts[1])
        case "asset": return .asset(parts[1])
        case "port": return pages[parts[1]].map(Page.port)
        case "chat": return .chat(parts[1])
        default: return .estimate(parts[1])
        }
    }

    var rehearsal: Rehearsal {
        Rehearsal(tab: Tab(rawValue: screen) ?? .home, month: month, scrollEnd: scrollEnd, pasteField: false,
                  query: query, filter: filter, sheet: sheet, focus: focus, period: period, cat: cat,
                  sub: sub, merchant: merchant, open: open, at: at,
                  sort: sort, pick: pick, part: part, pays: pays, payMonth: payMonth,
                  coins: coins, value: value, window: window, choice: choice)
    }

    /// Кошторис у потрібному стані: конфлікт, відмова, незбережене, відкрита шторка.
    @MainActor
    func rehearse(_ model: AppModel) async {
        guard let ledger = model.ledger, let desk = model.desk else { return }
        if sheet == "newEstimate" { model.presentNewEstimate(ledger) }
        // `pick` або `pick:<модель>`.
        if let sheet, sheet.hasPrefix("pick") {
            let chat: String? = if case .chat(let id) = page { id } else { nil }
            if sheet.hasPrefix("pick:") {
                desk.edit { $0.pickModel(ledger: ledger, chat: chat, id: String(sheet.dropFirst(5))) }
                desk.edit { $0.pickEffort(ledger: ledger, chat: chat, id: "high") }
            }
            if act == nil { model.presentPick(ledger, chat) }
        }
        // `bill:<номер>` — картка рахунку, `issue` — виставити зі сторінки рахунку.
        if let sheet, sheet.hasPrefix("bill:") { model.presentBill(String(sheet.dropFirst(5))) }
        if sheet == "issue", case .invoice(let key) = page,
           let form = desk.invoice(ledger, key, now: model.now)
        {
            if form.view().openQuestion != nil { desk.fill { form.setReplace(replace: false) } }
            await model.issueInvoice(form)
        }
        if let sheet, sheet.hasPrefix("form:") { rehearseForm(String(sheet.dropFirst(5)), model, ledger, desk) }
        if act != nil, screen == "advisor" || page == .chat(nil) {
            let chat: String? = if case .chat(let id) = page { id } else { nil }
            desk.setQuestion(chat, "А якщо відкладати 10 000 на місяць?")
            guard act != "typed", let talk = model.talk else { return }
            model.open(.chat(chat))
            let asked = Task { await talk.send(ledger, chat) }
            if act == "answered" { await asked.value }
        }
        guard case .estimate(let key) = page else { return }
        if act != nil {
            desk.edit(key) {
                try $0.setField(ledger: ledger, key: key, field: .tax, text: "10", now: model.now)
            }
        }
        if act == "save" { await desk.save(ledger, key, now: model.now) }
        guard let view = desk.estimate(ledger, key, now: model.now) else { return }
        if sheet == "menu" { model.presentEstimateMenu(ledger, view) }
        if sheet == "row", let row = view.rows.dropFirst(pick ?? 0).first { model.presentRow(key: key, row: row.row) }
    }

    /// `form:cash`, `sub`, `debt`, `edit`, `cat`, `like`, `note`, `who`, `refund`; операція — за `-choice`.
    @MainActor
    private func rehearseForm(_ name: String, _ model: AppModel, _ ledger: Ledger, _ desk: Desk) {
        let at = UInt32(choice)
        let op = ledger.opCard(id: at, now: model.now)?.edit?.id ?? ""
        let back = { @MainActor in model.closeSheet() }
        let set: @MainActor (FormKind, FormFieldId, String) -> Void = { kind, id, text in
            _ = desk.edit { $0.setForm(ledger: ledger, kind: kind, id: id, text: text, now: model.now) }
        }
        switch name {
        case "cash":
            if act != nil {
                set(.cash, .name, "Ринок")
                set(.cash, .amount, "350")
            }
            model.presentEntry(.cash)
        case "sub": model.presentEntry(.newSubscription)
        case "debt": model.presentEntry(.newDebt)
        case "edit":
            guard let key = ledger.regulars(now: model.now).active.first?.key else { return }
            model.presentEntry(.subscription(key: key), back: back)
        case "cat": model.presentEntry(.opCategory(op: op), back: back)
        case "like":
            set(.opCategory(op: op), .scope, "like")
            model.presentEntry(.opCategory(op: op), back: back)
        case "note": model.presentEntry(.opNote(op: op), back: back)
        case "who": model.presentEntry(.opDebt(op: op), back: back)
        case "refund": model.presentRefund(op, back: back)
        case "done": model.presentDone(Phrase(text: "Операцію додано", hidden: "Операцію додано"))
        default: break
        }
    }

    @MainActor
    func model() -> AppModel {
        let at = now ?? Self.madeAt + (data == "old" ? 5 * 86_400 : 0)
        let suite = "groshi-demo"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        let start = ContinuousClock.now
        // `-idle`: час іде вдесятеро швидше, щоб побачити замок за бездіяльністю.
        let clock = idle
            ? AppClock(wall: { at }, mono: { (ContinuousClock.now - start) * 10 },
                       sleep: { try await Task.sleep(for: $0 / 10, clock: .continuous) })
            : AppClock(wall: { at }, mono: { .zero },
                       sleep: { try await Task.sleep(for: $0, clock: .continuous) })
        let model = if let mac {
            AppModel(vault: DemoVault(), shelf: DemoShelf(), link: DemoLink(name: mac), defaults: defaults,
                     clock: clock, keepAwake: { _ in })
        } else {
            AppModel(vault: NoVault(), shelf: NoShelf(), link: NoLink(), defaults: defaults,
                     clock: clock, keepAwake: { _ in })
        }
        model.theme = theme
        model.hideSums = hidden
        guard mac == nil else { return model }
        switch screen {
        case "lock": model.stage = .locked
        case "pair", "scan": model.stage = .unpaired
        case "code": model.stage = .pairing(code: "482913")
        case "confirm": model.stage = .confirm
        case "gone": model.stage = .gone(.revoked)
        default:
            model.stage = .open
            model.ledger = demoLedger(name: data)
            model.reach = offline ? .offline : .ok
            model.note = offline ? "Mac не відповідає" : nil
        }
        return model
    }
}

struct DemoRoot: View {
    let demo: Demo
    @State private var model: AppModel?

    var body: some View {
        Group {
            if let model {
                Group {
                    if demo.mac != nil { RootView(model: model) } else { AppView(model: model) }
                }
                .environment(\.rehearsal, demo.rehearsal)
            } else {
                Theme.bg
            }
        }
        .task {
            let made = demo.model()
            if demo.mac != nil { await made.activated() }
            if let page = demo.page { made.open(page) }
            await demo.rehearse(made)
            model = made
            if demo.screen == "settings" { made.presentSettings() }
            if demo.screen == "scan" { made.presentScanner() }
            if demo.screen == "wipe" { made.presentWipe { made.presentSettings() } }
            // Ознака для `shots.sh`: апка на екрані, усе стоїть і шторка доїхала.
            while UIApplication.shared.applicationState != .active {
                try? await Task.sleep(for: .milliseconds(100))
            }
            if let path = demo.share,
               let html = try? Data(contentsOf: URL(filePath: path, relativeTo: URL.homeDirectory))
            {
                await made.share(html: html, name: "INV-2026-042")
                // Системне вікно їде довше за наші шторки.
                try? await Task.sleep(for: .seconds(2))
            }
            try? await Task.sleep(for: .milliseconds(900))
            try? Data().write(to: URL.temporaryDirectory.appending(path: "groshi-rehearsal-ready"))
        }
    }
}

private struct NoVault: Vault {
    func save(_ keys: Data) throws {}
    func open(reason: String) async throws -> Data { throw CancellationError() }
    func exists() -> Bool? { false }
    func erase() throws {}
}

private struct NoShelf: Shelf {
    func readMarks() throws -> Marks? { nil }
    func write(_ marks: Marks) throws {}
    func eraseMarks() throws {}
    func loadCopy() -> Data? { nil }
    func save(_ copy: Data) throws {}
    func eraseCopy() throws {}
    func has(_ flag: Flag) throws -> Bool { flag == .installed }
    func set(_ flag: Flag, _ on: Bool) throws {}
    func loadDrafts() throws -> Data { Data() }
    func save(drafts: Data) throws {}
    func eraseDrafts() throws {}
}

/// Обличчя впізнає завжди: щоб дійти до екранів і назад після замка.
private struct DemoVault: Vault {
    func save(_ keys: Data) throws {}
    func open(reason: String) async throws -> Data { Data() }
    func exists() -> Bool? { true }
    func erase() throws {}
}

/// Памʼятає лише чернетки, і лише доки апка жива.
private final class DemoShelf: Shelf, @unchecked Sendable {
    private let lock = NSLock()
    private var bytes = Data()

    func readMarks() throws -> Marks? { nil }
    func write(_ marks: Marks) throws {}
    func eraseMarks() throws {}
    func loadCopy() -> Data? { nil }
    func save(_ copy: Data) throws {}
    func eraseCopy() throws {}
    func has(_ flag: Flag) throws -> Bool { flag == .installed }
    func set(_ flag: Flag, _ on: Bool) throws {}
    func loadDrafts() throws -> Data { lock.withLock { bytes } }
    func save(drafts: Data) throws { lock.withLock { bytes = drafts } }
    func eraseDrafts() throws { lock.withLock { bytes = Data() } }
}

/// Mac один на весь показ: після замка він памʼятає збережене. `close` справжнього
/// зʼєднання закрило б його назавжди, тож замкнена сесія лише лишає його.
private final class DemoLink: MacLink, @unchecked Sendable {
    private let mac: DemoMac?

    init(name: String) { mac = demoPhone(name: name).map(DemoMac.init) }

    func pair(qr: String, events: any PairEvents) throws { throw PhoneError.BadQr }

    func unlock(keys: Data) throws -> any PhoneProtocol {
        guard let mac else { throw PhoneError.BadKeys }
        return mac
    }
}

private final class DemoMac: PhoneProtocol, @unchecked Sendable {
    private let phone: Phone

    init(phone: Phone) { self.phone = phone }

    /// Щоб було видно «Зберігаю…»: справжня мережа теж не миттєва.
    private func wait() { Thread.sleep(forTimeInterval: 0.6) }

    func close() {}
    func drafts(file: Data) throws -> Drafts { try phone.drafts(file: file) }
    func openCopy(sealed: Data, minSavedAt: Int64) throws -> Ledger {
        try phone.openCopy(sealed: sealed, minSavedAt: minSavedAt)
    }

    func fetch() throws -> Fetched {
        wait()
        return try phone.fetch()
    }

    func send(drafts: Drafts, request: Request) -> Sent {
        wait()
        return phone.send(drafts: drafts, request: request)
    }

    func ask(asked: Asked, events: any AnswerEvents) -> Answered { phone.ask(asked: asked, events: events) }
    func follow(id: String, events: any AnswerEvents) -> Answered { phone.follow(id: id, events: events) }
    func stopAsk(id: String) -> Bool { phone.stopAsk(id: id) }
}

private struct NoLink: MacLink {
    func pair(qr: String, events: any PairEvents) throws { throw PhoneError.BadQr }
    func unlock(keys: Data) throws -> any PhoneProtocol { throw PhoneError.BadKeys }
}
#endif
