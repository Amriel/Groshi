import Observation

/// «Останній запит перемагає»: пізня відповідь на старий запит зайва.
/// Поки нова рахується, лишається попередня; `nil` — відповіді ще не було.
@MainActor @Observable
final class Latest<Value: Equatable & Sendable> {
    private(set) var value: Value?
    @ObservationIgnored private var sequence = 0
    @ObservationIgnored private(set) var task: Task<Void, Never>?

    /// `pause` — затримка набору: проміжні запити не рахуються зовсім.
    func ask(pause: Duration? = nil, _ compute: @escaping @Sendable () -> Value) {
        sequence += 1
        let mine = sequence
        task?.cancel()
        task = Task { [weak self] in
            if let pause {
                try? await Task.sleep(for: pause)
                if Task.isCancelled { return }
            }
            let result = await offMain { compute() }
            guard let self, mine == self.sequence, case .success(let new) = result else { return }
            if self.value != new { self.value = new }
        }
    }
}

/// Усе, що «Операції» беруть у моста одним заходом поза головним потоком.
struct OpsAnswer: Equatable, Sendable {
    /// Копія, з якої ці рядки: поки рахується нова відповідь, `id` чинні лише в ній.
    let ledger: Ledger
    let span: OpsSpan
    let list: OpsList
    let period: Period
    var days: [OpDay] { list.days }

    init(ledger: Ledger, now: Int64, filter: OpFilter, query: String, period: Period = .all, cat: String? = nil,
         sub: String? = nil, merchant: String? = nil, regular: String? = nil, counted: Bool = false,
         sort: OpSort = .date, ascending: Bool = false)
    {
        self.ledger = ledger
        span = ledger.opsSpan()
        list = ledger.ops(now: now, query: OpsQuery(
            filter: filter, query: query, period: period, cat: cat, sub: sub, merchant: merchant, regular: regular,
            counted: counted, sort: sort, ascending: ascending))
        self.period = period
    }

    /// Операцій немає взагалі: вибирати категорію нема з чого.
    var noOps: Bool { span.first == nil }

    /// Не за датою міст віддає один блок без назви — рядки без заголовків днів.
    var flat: [OpRow]? {
        days.count == 1 && days[0].title.isEmpty ? days[0].rows : nil
    }

    static func == (a: OpsAnswer, b: OpsAnswer) -> Bool {
        a.ledger === b.ledger && a.span == b.span && a.list == b.list && a.period == b.period
    }

    static func emptyText(_ answer: OpsAnswer?) -> String? {
        guard let answer, answer.days.isEmpty else { return nil }
        if answer.span.last == nil { return "Операцій ще немає" }
        return answer.period == .all
            ? "Нічого не знайдено. Спробуйте іншу назву або суму."
            : "За цей період нічого немає"
    }

    /// Порожньо через вузький період: є куди його розширити.
    var offersAll: Bool { days.isEmpty && span.last != nil && period != .all }
}

extension OpDay {
    /// Стала між знімками: номер операції зсувається з кожною новою, і список
    /// після оновлення втрачав би місце.
    var key: String { ym + "|" + title }
}

/// Список залежить від часу лише датою за Mac. Її пояс апка не знає, але всі
/// пояси кратні чверті години, тож цього кроку досить і щохвилини не рахуємо.
func opsStep(_ now: Int64) -> Int64 {
    now / 900
}
