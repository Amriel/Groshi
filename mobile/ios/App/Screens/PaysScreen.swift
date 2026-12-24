import SwiftUI

/// Дві половини вкладки «Підписки».
enum PaysPart: String, CaseIterable {
    case subs, calendar

    var title: String { self == .subs ? "Підписки" : "Календар" }
}

struct PaysScreen: View {
    let model: AppModel
    let ledger: Ledger
    let periods: Periods
    @Binding var tab: Tab
    @Environment(\.shownReach) private var reach

    var body: some View {
        ScreenScroll {
            ScreenHead(title: "Підписки", fresh: ledger.status(now: model.now, reach: reach).bank)
            Segments(items: PaysPart.allCases, selected: periods.pays, title: \.title) { periods.pays = $0 }
                .background(Theme.surface3, in: RoundedRectangle(cornerRadius: 16))
                .padding(.bottom, 14)
            switch periods.pays {
            case .subs: SubsList(model: model, ledger: ledger, periods: periods, tab: $tab)
            case .calendar: PayCalendar(model: model, ledger: ledger, periods: periods)
            }
        }
    }
}

/// Місяць списань і надходжень, як календар на Mac.
private struct PayCalendar: View {
    let model: AppModel
    let ledger: Ledger
    let periods: Periods

    var body: some View {
        let month = ledger.payMonth(now: model.now, ym: periods.payMonth)
        VStack(alignment: .leading, spacing: 0) {
            header(month)
            Card(padding: 16) {
                Columns {
                    figure("Списання", month.out, Theme.text)
                    figure("Надходження", month.inc, Theme.success)
                }
                PhraseText(month.left).font(.footnote).foregroundStyle(Theme.textMute).padding(.top, 10)
                if let note = month.note {
                    Text(verbatim: note)
                        .font(.footnote)
                        .foregroundStyle(Theme.textMute)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.top, 2)
                }
            }
            .padding(.bottom, 14)
            if month.rows.isEmpty {
                NothingCard(text: "Подій немає")
            } else {
                Card { Divided(month.rows) { PayLine(row: $0, lines: 2) } }
            }
        }
        .modifier(KeepsHeight())
    }

    private func header(_ month: PayMonth) -> some View {
        // Поточний місяць лишається `nil`, щоб перегорнутися разом із календарем.
        let ym = Binding(get: { month.ym }, set: { periods.payMonth = $0 })
        return HStack(spacing: 4) {
            MonthArrow(icon: "chevron.left", label: "Попередній місяць", to: month.prev, ym: ym)
            Button { periods.payMonth = nil } label: {
                Text(verbatim: month.title)
                    .font(.headline)
                    .monospacedDigit()
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
                    .foregroundStyle(Theme.text)
                    .frame(maxWidth: .infinity, minHeight: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            // Не `disabled`: він зробив би назву блідою, ніби місяць недоступний.
            .allowsHitTesting(!month.current)
            .accessibilityHint(Text(verbatim: month.current ? "" : "Повертає до поточного місяця"))
            MonthArrow(icon: "chevron.right", label: "Наступний місяць", to: month.next, ym: ym)
        }
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
        .padding(.bottom, 6)
    }

    private func figure(_ name: String, _ sum: Sum, _ ink: Color) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(verbatim: name).font(.footnote).foregroundStyle(Theme.textMute).lineLimit(1)
                .minimumScaleFactor(0.7)
            SumText(sum).font(.title2.weight(.bold)).foregroundStyle(ink)
        }
        .accessibilityElement(children: .combine)
    }
}
