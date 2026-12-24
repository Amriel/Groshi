import CoreGraphics
import Observation

/// Підкатегорія без своєї категорії не розрізняється: назви повторюються.
struct SubKey: Hashable {
    let cat: String
    let sub: String
}

/// Підписка у відборі «Операцій»: шукає ключ, на чипі стоїть назва.
struct RegularKey: Hashable {
    let key: String
    let name: String
}

/// Вибрані періоди «Огляду» й «Операцій» — окремі. Живуть в `OpenScreen`: вкладки
/// знищують свої екрани, а замикання прибирає й цей стан.
@MainActor @Observable
final class Periods {
    /// `nil` — поточний місяць знімка: він сам рухається з новими даними.
    var home: Period? {
        // Розгорнуте належить періоду; нові дані знімка його не чіпають.
        didSet { if home != oldValue { collapse() } }
    }
    var ops = Period.all {
        didSet { if ops != oldValue { counted = false } }
    }
    /// Відбір за назвами, з яким прийшли з «Огляду» чи з картки.
    var cat: String?
    var sub: String?
    var merchant: String?
    var regular: RegularKey?
    /// Лише те, з чого складено суму рядка «Огляду».
    var counted = false
    /// Росте на кожен перехід за відбором: «Операції» скидають пошук і фільтр,
    /// інакше в списку було б менше, ніж обіцяла кнопка.
    private(set) var jump = 0

    /// Порядок списку «Операцій»; замок прибирає його разом з рештою стану.
    private(set) var sort = OpSort.date
    var ascending = false
    var plainOrder: Bool { sort == .date && !ascending }

    /// «Кошториси»: яка частина, відбір проєктів і розгорнуті борги.
    var part = BillsPart.projects
    var projects = ProjectFilter.all
    var openDebtors: Set<String> = []
    var backOpen = false

    /// «Підписки»: яка половина, місяць календаря (`nil` — поточний) і чи розгорнуто вимкнені.
    var pays = PaysPart.subs
    var payMonth: String?
    var offOpen = false

    /// «Інвестиції»: половина, вікно лінії й що вона показує — дохід чи вартість.
    var coins = false
    var window = PortWindow.all
    var profit = true

    var allCats = false
    var openCats: Set<String> = []
    var openSubs: Set<SubKey> = []
    var openShops: Set<String> = []
    @ObservationIgnored let drill = Drill()
    /// Докуди догорнуто «Огляд»; не для вигляду, бо міняється на кожен кадр гортання.
    @ObservationIgnored var homeTop: CGFloat = 0

    func show(period: Period, cat: String? = nil, sub: String? = nil, merchant: String? = nil,
              regular: RegularKey? = nil, counted: Bool = false)
    {
        ops = period
        (self.cat, self.sub, self.merchant, self.regular) = (cat, sub, merchant, regular)
        self.counted = counted
        jump += 1
    }

    /// Інше поле починає зі свого краю, як на Mac: назви — за абеткою, решта — зі старших.
    func choose(_ new: OpSort) {
        guard new != sort else { return }
        (sort, ascending) = (new, new == .merchant || new == .category)
    }

    /// Поточний місяць лишається `nil`, щоб рухатися з новими даними.
    func pickMonth(_ ym: String, current: String?) {
        home = ym == current ? nil : .month(ym: ym)
    }

    /// Вибір у самих «Операціях»: набране, фільтр і мерчант лишаються.
    func pickCat(_ name: String) {
        (cat, sub, counted) = (name, nil, false)
    }

    /// Без категорії її підкатегорія нічого не означає.
    func dropCat() {
        (cat, sub, counted) = (nil, nil, false)
    }

    func dropSub() {
        (sub, counted) = (nil, false)
    }

    func dropMerchant() {
        (merchant, counted) = (nil, false)
    }

    private func collapse() {
        (openCats, openSubs, openShops) = ([], [], [])
    }
}

/// Два дотики в календарі: початок, потім кінець. Дати — готові `yyyy-mm-dd`
/// від моста, тож порівнювати їх можна як рядки.
struct PeriodPick: Equatable {
    var start: String?
    var end: String?

    mutating func tap(_ iso: String) {
        guard let first = start, end == nil else {
            (start, end) = (iso, nil)
            return
        }
        (start, end) = (min(first, iso), max(first, iso))
    }

    /// Один вибраний день — період в один день.
    var bounds: (from: String, to: String)? {
        start.map { ($0, end ?? $0) }
    }

    func contains(_ iso: String) -> Bool {
        guard let bounds else { return false }
        return iso >= bounds.from && iso <= bounds.to
    }
}
