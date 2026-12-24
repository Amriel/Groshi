import SwiftUI

/// Дні місяця. Шість тижнів і рядок днів тижня: шторка не стрибає між місяцями.
struct MonthGrid: View {
    static let cell: CGFloat = 44
    static let weekRow: CGFloat = 20
    static let height = weekRow + cell * 6

    let month: CalMonth
    /// Край вибору залито, середина — смугою.
    var edge: (String) -> Bool
    var inside: (String) -> Bool = { _ in false }
    let tap: (String) -> Void

    var body: some View {
        let lead = Int(month.lead)
        VStack(spacing: 0) {
            HStack(spacing: 0) {
                ForEach(["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Нд"], id: \.self) { name in
                    Text(verbatim: name)
                        .font(.caption)
                        .foregroundStyle(Theme.textMute)
                        .lineLimit(1)
                        .minimumScaleFactor(0.5)
                        .frame(maxWidth: .infinity)
                }
            }
            .frame(height: Self.weekRow)
            .accessibilityHidden(true)
            ForEach(0..<6, id: \.self) { week in
                HStack(spacing: 0) {
                    ForEach(0..<7, id: \.self) { weekday in
                        let index = week * 7 + weekday - lead
                        if month.days.indices.contains(index) {
                            day(month.days[index])
                        } else {
                            Color.clear.frame(maxWidth: .infinity)
                        }
                    }
                }
                .frame(height: Self.cell)
            }
        }
    }

    private func day(_ day: CalDay) -> some View {
        let edge = edge(day.iso)
        let inside = inside(day.iso)
        let ink = edge ? Theme.accentContrast : day.on ? Theme.text : Theme.textMute.opacity(0.4)
        return Button { tap(day.iso) } label: {
            VStack(spacing: 3) {
                Text(verbatim: String(day.n))
                    .font(.subheadline.weight(day.today ? .bold : .regular))
                    .monospacedDigit()
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
                // Цятка тримає місце й без витрат: числа стоять в один ряд.
                Circle()
                    .fill(ink)
                    .frame(width: 5, height: 5)
                    .opacity(day.level > 0 ? 0.25 + 0.6 * day.level : 0)
            }
            .foregroundStyle(ink)
            .frame(maxWidth: .infinity, minHeight: Self.cell)
            .background {
                if edge {
                    RoundedRectangle(cornerRadius: 10).fill(Theme.accent).padding(1)
                } else if inside {
                    Theme.surface3.padding(.vertical, 1)
                }
            }
            .overlay {
                if day.today {
                    RoundedRectangle(cornerRadius: 10).strokeBorder(Theme.accentInk, lineWidth: 1).padding(1)
                }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!day.on)
        .accessibilityLabel(Text(verbatim: day.today ? day.spoken + ", сьогодні" : day.spoken))
        .accessibilityAddTraits(edge || inside ? .isSelected : [])
    }
}

/// Стрілка до сусіднього місяця; без нього лишається блідою й місце тримає.
struct MonthArrow: View {
    let icon: String
    let label: String
    let to: String?
    @Binding var ym: String

    var body: some View {
        Button { if let to { ym = to } } label: {
            Image(systemName: icon)
                .font(.system(size: 15, weight: .semibold))
                .foregroundStyle(to != nil ? Theme.textDim : Theme.textMute.opacity(0.35))
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(to == nil)
        .accessibilityLabel(Text(verbatim: label))
    }
}

extension AppModel {
    /// Вибір одного дня: дата рахунку чи оплати. Дотик до дня вибирає й закриває.
    /// `iso` — вибраний зараз; `back` — куди веде «Назад», інакше шторка закривається.
    /// `coming` — дата ще попереду: минулі дні бліді; `past` — уже минула: бліді майбутні.
    func presentDay(_ title: String, ledger: Ledger, iso: String?, coming: Bool = false, past: Bool = false,
                    back: (@MainActor () -> Void)? = nil,
                    apply: @escaping @MainActor (String) -> Void)
    {
        present("day") { [unowned self] in
            DaySheet(title: title, ledger: ledger, now: self.now, iso: iso, coming: coming, past: past) {
                back?() ?? self.closeSheet()
            } apply: { day in
                self.closeSheet()
                apply(day)
            }
        }
    }
}

private struct DaySheet: View {
    let title: String
    let ledger: Ledger
    let now: Int64
    let iso: String?
    let coming: Bool
    let past: Bool
    let back: @MainActor () -> Void
    let apply: @MainActor (String) -> Void
    @State private var ym: String

    init(title: String, ledger: Ledger, now: Int64, iso: String?, coming: Bool, past: Bool,
         back: @escaping @MainActor () -> Void, apply: @escaping @MainActor (String) -> Void)
    {
        (self.title, self.ledger, self.now, self.iso) = (title, ledger, now, iso)
        (self.coming, self.past, self.back, self.apply) = (coming, past, back, apply)
        let shown = iso.map { String($0.prefix(7)) }.flatMap { ledger.anyMonth(ym: $0, now: now).days.isEmpty ? nil : $0 }
        _ym = State(initialValue: shown ?? ledger.opsSpan().last ?? "")
    }

    var body: some View {
        let month = coming ? ledger.comingMonth(ym: ym, now: now)
            : past ? ledger.pastMonth(ym: ym, now: now) : ledger.anyMonth(ym: ym, now: now)
        VStack(alignment: .leading, spacing: 0) {
            SheetTitle(title: title).padding(.bottom, -8)
            HStack(spacing: 4) {
                MonthArrow(icon: "chevron.left", label: "Попередній місяць", to: month.prev, ym: $ym)
                Text(verbatim: month.title)
                    .font(.headline)
                    .monospacedDigit()
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
                    .foregroundStyle(Theme.text)
                    .frame(maxWidth: .infinity)
                MonthArrow(icon: "chevron.right", label: "Наступний місяць", to: month.next, ym: $ym)
            }
            .dynamicTypeSize(...DynamicTypeSize.accessibility2)
            MonthGrid(month: month, edge: { $0 == iso }, tap: apply)
                .frame(height: MonthGrid.height, alignment: .top)
                .dynamicTypeSize(...DynamicTypeSize.accessibility1)
            Button { back() } label: { Text(verbatim: "Назад") }
                .buttonStyle(Quiet())
                .padding(.top, 8)
                .dynamicTypeSize(...DynamicTypeSize.accessibility2)
        }
    }
}
