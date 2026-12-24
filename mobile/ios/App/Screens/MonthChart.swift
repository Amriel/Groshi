import SwiftUI

/// Витрати й надходження по місяцях: гортається вбік, дотик вибирає місяць.
/// Чисел на графіку немає, тож «око» ховає лише голос.
struct MonthChart: View {
    let bars: [MonthBar]
    let selected: String
    let pick: (String) -> Void

    var body: some View {
        Block(title: "По місяцях") {
            Card(padding: 16) {
                Flow {
                    legend("Витрати", Theme.textDim)
                    legend("Надходження", Theme.success)
                }
                .padding(.bottom, 10)
                MonthColumns(bars: bars.map { bar in
                    MonthColumns.Bar(ym: bar.ym, short: bar.short, year: bar.year, spoken: bar.spoken,
                                     sticks: [(bar.exp, Theme.textDim), (bar.inc, Theme.success)])
                }, selected: selected, pick: pick)
            }
        }
    }

    private func legend(_ name: String, _ color: Color) -> some View {
        HStack(spacing: 7) {
            CatDot(color)
            Text(verbatim: name).font(.footnote).foregroundStyle(Theme.textDim)
        }
    }
}

/// Самі стовпчики: один чи два на місяць.
struct MonthColumns: View {
    struct Bar {
        let ym, short, year: String
        let spoken: Phrase
        let sticks: [(share: Double, color: Color)]
    }

    let bars: [Bar]
    let selected: String
    let pick: (String) -> Void
    @Environment(\.hideSums) private var hidden

    private static let height: CGFloat = 96

    var body: some View {
        ScrollView(.horizontal) {
            HStack(alignment: .bottom, spacing: 4) {
                ForEach(bars, id: \.ym) { column($0) }
            }
        }
        .scrollIndicators(.hidden)
        // Найновіший праворуч, і з нього починаємо.
        .defaultScrollAnchor(.trailing)
        // Більші підписи зʼїли б увесь ряд: на екрані лишалося б два місяці.
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
    }

    private func column(_ bar: Bar) -> some View {
        let on = bar.ym == selected
        // Рік — кожні пів року й скраю: на екрані 7–8 місяців, тож один видно завжди.
        // Решта тримає порожнє місце тієї ж висоти.
        let year = bar.ym.hasSuffix("-01") || bar.ym.hasSuffix("-07") || bar.ym == bars.first?.ym
            || bar.ym == bars.last?.ym
        return Button { pick(bar.ym) } label: {
            VStack(spacing: 4) {
                HStack(alignment: .bottom, spacing: 3) {
                    ForEach(bar.sticks.indices, id: \.self) { stick(bar.sticks[$0].share, bar.sticks[$0].color) }
                }
                .frame(height: Self.height, alignment: .bottom)
                Text(verbatim: bar.short)
                    .font(.caption.weight(on ? .bold : .regular))
                    .foregroundStyle(on ? Theme.text : Theme.textMute)
                    .fixedSize()
                Text(verbatim: bar.year)
                    .font(.caption2)
                    .monospacedDigit()
                    .foregroundStyle(Theme.textMute)
                    .fixedSize()
                    .opacity(year ? 1 : 0)
            }
            .padding(.horizontal, 4)
            .padding(.vertical, 6)
            .frame(minWidth: 44, minHeight: 44)
            .background(on ? Theme.surface3 : .clear, in: RoundedRectangle(cornerRadius: 10))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(verbatim: hidden ? bar.spoken.hidden : bar.spoken.text))
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private func stick(_ share: Double, _ color: Color) -> some View {
        // Малий місяць не має зникати зовсім.
        RoundedRectangle(cornerRadius: 3)
            .fill(color)
            .frame(width: bars.first?.sticks.count == 1 ? 20 : 11, height: share > 0 ? max(3, Self.height * share) : 0)
    }
}
