import SwiftUI

private extension OpSort {
    var name: String {
        switch self {
        case .date: "Дата"
        case .amount: "Сума"
        case .merchant: "Мерчант"
        case .category: "Категорія"
        }
    }

    /// Напрямок словами: стрілка сама не каже, що буде зверху.
    func direction(ascending: Bool) -> String {
        switch self {
        case .date: ascending ? "Старіші зверху" : "Новіші зверху"
        case .amount: ascending ? "Менші зверху" : "Більші зверху"
        case .merchant, .category: ascending ? "Від А до Я" : "Від Я до А"
        }
    }
}

extension AppModel {
    func presentOrder(_ periods: Periods) {
        present("order") { OrderSheet(periods: periods) }
    }
}

/// Кнопка порядку сталої ширини; не типовий порядок видно за інверсією.
struct OrderButton: View {
    let periods: Periods
    let open: () -> Void

    var body: some View {
        let plain = periods.plainOrder
        Button(action: open) {
            Text(verbatim: "Категорія ↓")
                .hidden()
                .overlay { Text(verbatim: "\(periods.sort.name) \(periods.ascending ? "↑" : "↓")") }
                .font(.footnote.weight(.semibold))
                .lineLimit(1)
                .foregroundStyle(plain ? Theme.text : Theme.bg)
                .padding(.horizontal, 12)
                .frame(minHeight: 44)
                .background(plain ? Theme.surface : Theme.text, in: RoundedRectangle(cornerRadius: 12))
                .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(plain ? Theme.border : .clear, lineWidth: 1))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
        .accessibilityLabel(Text(verbatim: "Порядок"))
        .accessibilityValue(Text(verbatim:
            "\(periods.sort.name), \(periods.sort.direction(ascending: periods.ascending))"))
    }
}

/// Готівка: банк про неї не знає, тож її записують самі.
struct AddButton: View {
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            Image(systemName: "plus")
                .font(.system(size: 17, weight: .semibold))
                .foregroundStyle(Theme.text)
                .frame(width: 44, height: 44)
                .background(Theme.surface, in: RoundedRectangle(cornerRadius: 12))
                .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(Theme.border, lineWidth: 1))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(verbatim: "Додати готівку"))
    }
}

struct OrderSheet: View {
    let periods: Periods
    @Environment(AppModel.self) private var model

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(verbatim: "Порядок операцій")
                .font(.title2.weight(.bold))
                .foregroundStyle(Theme.text)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityAddTraits(.isHeader)
            Card(fill: Theme.surface2) {
                Divided([OpSort.date, .amount, .merchant, .category]) { sort in
                    choice(sort.name, on: periods.sort == sort) { periods.choose(sort) }
                }
            }
            .padding(.vertical, 14)
            Card(fill: Theme.surface2) {
                Divided([false, true]) { up in
                    choice(periods.sort.direction(ascending: up), on: periods.ascending == up) {
                        periods.ascending = up
                    }
                }
            }
            .padding(.bottom, 14)
            Button { model.closeSheet() } label: { Text(verbatim: "Готово") }
                .buttonStyle(Quiet())
        }
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
    }

    private func choice(_ name: String, on: Bool, pick: @escaping () -> Void) -> some View {
        Button(action: pick) {
            HStack(spacing: 12) {
                Text(verbatim: name)
                    .font(.subheadline.weight(on ? .semibold : .regular))
                    .foregroundStyle(Theme.text)
                    .frame(maxWidth: .infinity, alignment: .leading)
                // Місце під позначку стале: назва не переноситься інакше після вибору.
                Image(systemName: "checkmark")
                    .font(.system(size: 15, weight: .bold))
                    .foregroundStyle(Theme.accentInk)
                    .opacity(on ? 1 : 0)
                    .accessibilityHidden(true)
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
            .frame(minHeight: 48)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}
