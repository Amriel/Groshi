import SwiftUI

extension AppModel {
    /// Одна шторка на «Огляд» і «Операції»; вибір закриває її.
    func presentPeriod(ledger: Ledger, current: Period, years: Bool = false,
                       apply: @escaping @MainActor (Period) -> Void)
    {
        present("period") { [unowned self] in
            PeriodSheet(ledger: ledger, now: self.now, current: current, years: years) { period in
                apply(period)
                self.closeSheet()
            }
        }
    }
}

/// Назва періоду зі значком календаря; ширина стала, щоб сусіди не їздили за
/// довжиною назви.
struct PeriodButton: View {
    let title: String
    /// Назва, за якою тримається ширина.
    let sample: String
    var font = Font.footnote.weight(.semibold)
    /// У закріпленому ряду напис на великому шрифті забрав би все поле пошуку.
    var iconWhenLarge = false
    let open: () -> Void
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        Button(action: open) {
            HStack(spacing: 6) {
                if !size.isAccessibilitySize {
                    Text(verbatim: sample)
                        .hidden()
                        .overlay {
                            Text(verbatim: title)
                                .multilineTextAlignment(.center)
                                .lineLimit(2)
                                .minimumScaleFactor(0.6)
                                .frame(height: 40)
                        }
                } else if !iconWhenLarge {
                    Text(verbatim: title)
                        .multilineTextAlignment(.leading)
                        .fixedSize(horizontal: false, vertical: true)
                }
                // Значок не росте зі шрифтом: ряд закріплений і зʼїв би список.
                Image(systemName: "calendar")
                    .font(.system(size: iconWhenLarge && size.isAccessibilitySize ? 20 : 15))
            }
            .font(font)
            .monospacedDigit()
            .foregroundStyle(Theme.text)
            .padding(.horizontal, 10)
            .frame(minWidth: 44, minHeight: 44)
            .background(Theme.surface, in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(Theme.border, lineWidth: 1))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(verbatim: "Період"))
        .accessibilityValue(Text(verbatim: title))
        .accessibilityShowsLargeContentViewer { Text(verbatim: title) }
    }
}

enum PeriodPreset: CaseIterable {
    case month, three, half, year, all, custom

    var name: String {
        switch self {
        case .month: "Місяць"
        case .three: "3 місяці"
        case .half: "Півроку"
        case .year: "Рік"
        case .all: "Весь час"
        case .custom: "Свій"
        }
    }

    /// Готовий відрізок; місяць і свій період самі нічого не означають.
    var period: Period? {
        switch self {
        case .three: .three
        case .half: .half
        case .year: .year
        case .all: .all
        case .month, .custom: nil
        }
    }

    init(_ period: Period) {
        switch period {
        case .month: self = .month
        case .three: self = .three
        case .half: self = .half
        case .year: self = .year
        case .all: self = .all
        case .custom: self = .custom
        }
    }
}

/// Відрізки «Огляду» одним дотиком, як на Mac. Свої дати — за кнопкою з календарем:
/// шоста кнопка на вузькому екрані лишила б від назв огризки.
struct PeriodRow: View {
    let current: Period
    /// `nil` — поточний місяць.
    let pick: (Period?) -> Void

    var body: some View {
        Segments(items: PeriodPreset.allCases.filter { $0 != .custom }, selected: PeriodPreset(current),
                 title: \.name, small: true) { pick($0.period) }
    }
}

struct PeriodSheet: View {
    let ledger: Ledger
    let now: Int64
    let current: Period
    let apply: @MainActor (Period) -> Void
    private let last: String?
    @State private var ym: String
    @State private var pick: PeriodPick
    @State private var years: Bool
    @Environment(\.dynamicTypeSize) private var size

    init(ledger: Ledger, now: Int64, current: Period, years: Bool = false,
         apply: @escaping @MainActor (Period) -> Void)
    {
        self.ledger = ledger
        self.now = now
        self.current = current
        self.apply = apply
        last = ledger.opsSpan().last
        let bounds = ledger.periodBounds(now: now, period: current)
        var shown = bounds.map { String($0.to.prefix(7)) } ?? last ?? ""
        if case .month(let month) = current { shown = month }
        _ym = State(initialValue: shown)
        var selected = PeriodPick()
        if case .custom = current, let bounds { selected = PeriodPick(start: bounds.from, end: bounds.to) }
        _pick = State(initialValue: selected)
        _years = State(initialValue: years)
    }

    var body: some View {
        let month = ledger.calendar(ym: ym, now: now)
        // Без заголовка: з ним на екрані 375×667 кнопки опинялися б під краєм.
        VStack(alignment: .leading, spacing: 0) {
            presets
            header(month)
                .padding(.top, 4)
            Group {
                if years {
                    yearList
                } else {
                    MonthGrid(month: month, edge: { $0 == pick.bounds?.from || $0 == pick.bounds?.to },
                              inside: pick.contains) { pick.tap($0) }
                }
            }
            // Та сама висота, коли замість днів стає сітка місяців.
            .frame(height: MonthGrid.height, alignment: .top)
            .dynamicTypeSize(...DynamicTypeSize.accessibility1)
            footer(month)
        }
    }

    // MARK: - Готові відрізки

    private var presets: some View {
        let chosen = pick.start != nil ? PeriodPreset.custom : PeriodPreset(current)
        return VStack(spacing: 8) {
            ForEach([Array(PeriodPreset.allCases.prefix(3)), Array(PeriodPreset.allCases.suffix(3))], id: \.self) { row in
                HStack(spacing: 8) {
                    ForEach(row, id: \.self) { preset in
                        Button { take(preset) } label: {
                            Text(verbatim: preset.name)
                                .font(.subheadline.weight(.semibold))
                                .lineLimit(1)
                                .minimumScaleFactor(0.6)
                                .foregroundStyle(preset == chosen ? Theme.bg : Theme.text)
                                .padding(.horizontal, 6)
                                .frame(maxWidth: .infinity, minHeight: 44)
                                .background(preset == chosen ? Theme.text : Theme.surface3,
                                            in: RoundedRectangle(cornerRadius: 12))
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityAddTraits(preset == chosen ? .isSelected : [])
                    }
                }
            }
        }
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
    }

    private func take(_ preset: PeriodPreset) {
        switch preset {
        case .month: if let last { apply(.month(ym: last)) }
        // Показує в календарі те, що пораховано зараз: далі його можна підправити.
        case .custom:
            if pick.start == nil, let bounds = ledger.periodBounds(now: now, period: current) {
                pick = PeriodPick(start: bounds.from, end: bounds.to)
                ym = String(bounds.to.prefix(7))
            }
            years = false
        default: if let period = preset.period { apply(period) }
        }
    }

    // MARK: - Календар

    private func header(_ month: CalMonth) -> some View {
        HStack(spacing: 4) {
            arrow("chevron.left", "Попередній місяць", to: month.prev)
            Button { years.toggle() } label: {
                HStack(spacing: 6) {
                    Text(verbatim: month.title)
                        .font(.headline)
                        .monospacedDigit()
                        .lineLimit(1)
                        .minimumScaleFactor(0.6)
                    Image(systemName: years ? "chevron.up" : "chevron.down")
                        .font(.system(size: 13, weight: .semibold))
                }
                .foregroundStyle(Theme.text)
                .frame(maxWidth: .infinity, minHeight: 44)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityHint(Text(verbatim: "Вибрати місяць і рік"))
            arrow("chevron.right", "Наступний місяць", to: month.next)
        }
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
    }

    private func arrow(_ name: String, _ label: String, to target: String?) -> some View {
        MonthArrow(icon: name, label: label, to: target, ym: $ym)
            // Над сіткою місяців стрілки не потрібні, але місце тримають.
            .opacity(years ? 0 : 1)
            .accessibilityHidden(years)
    }

    private var yearList: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                ForEach(ledger.calYears(now: now), id: \.title) { year in
                    Text(verbatim: year.title)
                        .font(.footnote.weight(.semibold))
                        .monospacedDigit()
                        .foregroundStyle(Theme.textMute)
                        .accessibilityAddTraits(.isHeader)
                    LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 6), count: 4), spacing: 6) {
                        ForEach(year.months, id: \.ym) { month in
                            Button {
                                ym = month.ym
                                years = false
                            } label: {
                                Text(verbatim: month.short)
                                    .font(.subheadline.weight(.semibold))
                                    .lineLimit(1)
                                    .minimumScaleFactor(0.5)
                                    .foregroundStyle(month.ym == ym ? Theme.bg
                                        : month.on ? Theme.text : Theme.textMute.opacity(0.4))
                                    .frame(maxWidth: .infinity, minHeight: 44)
                                    .background(month.ym == ym ? Theme.text : Theme.surface2,
                                                in: RoundedRectangle(cornerRadius: 10))
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .disabled(!month.on)
                            .accessibilityAddTraits(month.ym == ym ? .isSelected : [])
                        }
                    }
                }
            }
            .padding(.top, 6)
        }
        .scrollIndicators(.hidden)
    }

    // MARK: - Підсумок вибору

    private func footer(_ month: CalMonth) -> some View {
        VStack(spacing: 8) {
            Text(verbatim: pick.bounds.map { ledger.calRange(from: $0.from, to: $0.to, now: now) }
                ?? (years ? "Виберіть місяць" : "Торкніться першого дня"))
                .font(.footnote)
                .monospacedDigit()
                .foregroundStyle(Theme.textDim)
                .multilineTextAlignment(.center)
                .lineLimit(size.isAccessibilitySize ? 2 : 1, reservesSpace: true)
                .minimumScaleFactor(0.7)
                .frame(maxWidth: .infinity)
            let row = size.isAccessibilitySize ? AnyLayout(VStackLayout(spacing: 8)) : AnyLayout(HStackLayout(spacing: 8))
            row {
                Button("Весь місяць") { apply(.month(ym: month.ym)) }
                    .buttonStyle(Quiet())
                    .disabled(month.days.isEmpty)
                Button("Показати") {
                    if let bounds = pick.bounds { apply(.custom(from: bounds.from, to: bounds.to)) }
                }
                .buttonStyle(Main())
                .disabled(pick.bounds == nil)
                .opacity(pick.bounds == nil ? 0.4 : 1)
            }
        }
        .padding(.top, 8)
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
    }
}
