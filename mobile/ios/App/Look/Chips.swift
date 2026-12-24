import SwiftUI

/// Кнопка відбору в ряду, що гортається вбік.
struct FilterChip: View {
    let title: String
    let on: Bool
    /// Крапка типу робіт.
    var slot: UInt8?
    let pick: () -> Void

    var body: some View {
        Button(action: pick) {
            HStack(spacing: 8) {
                if let slot { CatDot(slot: slot) }
                Text(verbatim: title).font(.subheadline.weight(.semibold))
            }
            .foregroundStyle(on ? Theme.bg : Theme.textDim)
            .fixedSize()
            .padding(.horizontal, 15)
            .frame(minHeight: 44)
            .background(on ? Theme.text : Theme.surface, in: Capsule())
            .overlay(Capsule().strokeBorder(on ? .clear : Theme.border, lineWidth: 1))
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

/// Ряд чипів одного вибору. До країв екрана: обрізана на полі кнопка здавалася б
/// зламаною, а вибрана не лишається за краєм.
struct ChipRow<Value: Hashable>: View {
    let items: [(value: Value, title: String)]
    let selected: Value
    let pick: (Value) -> Void

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView(.horizontal) {
                HStack(spacing: 6) {
                    ForEach(items, id: \.value) { item in
                        FilterChip(title: item.title, on: item.value == selected) { pick(item.value) }
                            .id(item.value)
                    }
                }
            }
            .scrollIndicators(.hidden)
            .scrollClipDisabled()
            .onChange(of: selected, initial: true) { proxy.scrollTo(selected) }
        }
    }
}
