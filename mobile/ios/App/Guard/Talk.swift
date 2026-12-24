import Foundation
import Observation

/// Питання Порадникові й відповідь, що пишеться; одне за раз. Живе від розблокування до
/// замка, як і `Desk`: після Face ID поставлене береться з чернеток.
@MainActor @Observable
final class Talk {
    /// Те, що розмова просить в апки.
    struct Host {
        /// Тривають, доки Mac пише. `closed` — апку вже замкнули.
        var ask: @MainActor (Asked, any AnswerEvents) async -> Answered
        var follow: @MainActor (String, any AnswerEvents) async -> Answered
        /// `false` — зупинити не вийшло.
        var stop: @MainActor (String) async -> Bool
        var refresh: @MainActor () async -> Void
        /// Mac дав новій розмові номер.
        var named: @MainActor (String) -> Void
        var revoked: @MainActor () -> Void
        var now: @MainActor () -> Int64
    }

    struct Answer {
        let id: String
        var chat: String?
        /// Порожнє, коли питання не з цього запуску й не з чернеток: воно є у знімку.
        let question: [TextBlock]
        /// Чим спитали; після замка й у чужих питань — `nil`, якщо Mac моделей не передав.
        var who: String?
        /// Скільки повідомлень було в розмові до питання; після замка вже невідомо.
        let before: Int?
        var body: [TextBlock] = []
        var looks: String?
        /// `nil` — ще пише.
        var end: Answered?
    }

    /// Лишається й після кінця, доки те саме не прийде у знімку: інакше відповідь на мить зникала б.
    private(set) var answer: Answer?
    private(set) var stopping = false
    /// Питання пишеться на диск: другий дотик тим часом поставив би його вдруге.
    private(set) var sending = false

    @ObservationIgnored private let desk: Desk
    @ObservationIgnored private let host: Host
    @ObservationIgnored private var closed = false

    init(desk: Desk, host: Host) {
        self.desk = desk
        self.host = host
    }

    var running: Bool { answer.map { $0.end == nil } ?? false }

    /// Номер дописаної відповіді: знімок, який почнуть брати тепер, уже матиме її цілою.
    var answered: String? {
        switch answer?.end {
        case .done, .stopped, .failed: answer?.id
        default: nil
        }
    }

    /// Відповідь цієї розмови. Після замка сторінка вже може знати номер нової розмови, а
    /// питання ще ні: тоді вона одна така, якої немає у знімку.
    func answer(in chat: String?, known: Bool) -> Answer? {
        guard let answer, answer.chat == chat || (answer.chat == nil && !known) else { return nil }
        return answer
    }

    // MARK: - Дії

    /// `ready` — готове питання; набране в полі лишається там.
    func send(_ ledger: Ledger, _ chat: String?, _ ready: String? = nil) async {
        guard !closed, !running, !sending else { return }
        sending = true
        let before = chat.flatMap { ledger.chat(id: $0, now: host.now()) }?.msgs.count ?? 0
        let asked = await desk.beginAsk(ledger, chat, ready, now: host.now())
        sending = false
        guard let asked, !closed else { return }
        answer = Answer(id: asked.id, chat: chat, question: asked.body, who: asked.who, before: before)
        await ask(asked)
    }

    /// Поставлене раніше, кінець якого невідомий: після замка чи обриву. Спершу лише питаємо,
    /// що з ним; удруге Mac того самого номера й так не запустить.
    func resume() async {
        guard !closed, !running, !sending else { return }
        guard let asked = desk.asked() else {
            // Стежили за відповіддю зі знімка: у чернетках про неї нічого немає.
            guard let known = answer, case .lost = known.end else { return }
            answer?.end = nil
            return await follow(known.id)
        }
        let known = answer?.id == asked.id ? answer : nil
        answer = Answer(id: asked.id, chat: known?.chat ?? asked.chat, question: asked.body, who: asked.who,
                        before: known?.before, body: known?.body ?? [])
        await follow(asked.id)
    }

    /// Відповідь, яку показав знімок, а в чернетках про неї нічого немає.
    func watch(_ chat: String, _ id: String) async {
        guard !closed, !running, !sending, answer?.id != id, desk.asked() == nil else { return }
        answer = Answer(id: id, chat: chat, question: [], before: nil)
        await follow(id)
    }

    func stop() async {
        guard let id = answer?.id, running, !stopping else { return }
        stopping = true
        // Вдалося — кінець скаже сама відповідь.
        guard await !host.stop(id), !closed, answer?.id == id, running else { return }
        stopping = false
        desk.tell("Не вийшло зупинити: Mac не відповів")
    }

    /// Прийшов новий знімок; `answered` — яким воно було, коли його почали брати.
    func landed(_ answered: String?) {
        guard let answer else { return }
        if case .lost = answer.end {
            Task { await resume() }
        } else if answer.id == answered {
            self.answer = nil
        }
    }

    func close() {
        closed = true
        answer = nil
    }

    // MARK: - Нутрощі

    private func ask(_ asked: Asked) async {
        await finish(asked.id, await host.ask(asked, relay(asked.id)))
    }

    private func follow(_ id: String) async {
        await finish(id, await host.follow(id, relay(id)))
    }

    private func relay(_ id: String) -> Relay {
        Relay { [weak self] live in self?.show(id, live) }
    }

    private func show(_ id: String, _ live: Live) {
        guard !closed, running, answer?.id == id else { return }
        answer?.body = live.body
        answer?.looks = live.looks
        if let chat = live.chat, answer?.chat != chat {
            answer?.chat = chat
            host.named(chat)
        }
    }

    private func finish(_ id: String, _ end: Answered) async {
        // Відʼєднання чинне, навіть якщо апку тим часом замкнули.
        if case .revoked = end { return host.revoked() }
        guard !closed, answer?.id == id else { return }
        stopping = false
        if case .missing = end { return await again(id) }
        // Спершу кінець, тоді диск: доки він пише, «Зупинити» вже не мало б чого спиняти.
        answer?.end = end
        await desk.endAsk(id, end)
        guard !closed else { return }
        switch end {
        case .refused(let why):
            answer = nil
            desk.tell(why)
        case .off:
            answer = nil
            desk.tell("Питання з iPhone вимкнено на Mac")
            await host.refresh()
        case .done, .stopped, .failed:
            await host.refresh()
        case .lost, .closed, .missing, .revoked:
            break
        }
    }

    /// Mac про питання не знає.
    private func again(_ id: String) async {
        let mine = desk.asked()?.id == id
        if mine, let asked = await desk.resumeAsk(id, now: host.now()) { return await ask(asked) }
        guard !closed else { return }
        answer = nil
        if mine { desk.tell("Не знаю, чи дійшло питання. Перегляньте розмову") }
        await host.refresh()
    }
}

/// Стани приходять із потоку Rust. Через чергу, а не `Task`: та тримає їхній порядок.
private final class Relay: AnswerEvents {
    private let act: @MainActor @Sendable (Live) -> Void

    init(_ act: @escaping @MainActor @Sendable (Live) -> Void) {
        self.act = act
    }

    func show(live: Live) {
        DispatchQueue.main.async { [act] in MainActor.assumeIsolated { act(live) } }
    }
}

/// Рядок розмови: повідомлення зі знімка чи те, що пишеться просто зараз.
struct ChatLine: Equatable {
    var mine: Bool
    var body: [TextBlock]
    var note: Phrase?
    var error: Phrase?
}

extension Talk.Answer {
    /// Повідомлення знімка й ця відповідь разом, кожне по одному разу. Знімок міг прийти до
    /// питання, посеред відповіді чи вже після неї.
    func lines(_ chat: ChatView?) -> [ChatLine] {
        var past = chat?.msgs.map(ChatLine.init) ?? []
        if chat?.live != id {
            // Знімок уже має все: слідкувати було лише за чим, поки він був старий.
            if question.isEmpty { return past }
            let same = past.lastIndex(where: \.mine).flatMap { past[$0].body == question ? $0 : nil }
            past = Array(past.prefix(before ?? same ?? past.count))
            past.append(ChatLine(mine: true, body: question))
        }
        past.append(ChatLine(mine: false, body: body.isEmpty ? chat?.tail ?? [] : body))
        return past
    }
}

extension ChatLine {
    init(_ said: SaidView) {
        self.init(mine: said.mine, body: said.body, note: said.note, error: said.error)
    }
}
