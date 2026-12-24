import SwiftUI

/// Ряд пошуку й періоду; лишається на екрані, поки гортається історія.
struct OpsBar: View {
    @Binding var query: String
    var focused: FocusState<Bool>.Binding
    let period: String
    let pick: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            field
            PeriodButton(title: period, sample: "Листопад", iconWhenLarge: true, open: pick)
        }
        .padding(.top, 4)
        .padding(.bottom, 6)
        // До країв екрана: під рядом проїжджають фільтри, а вони ширші за нього.
        .background(Theme.bg.padding(.horizontal, -16))
    }

    private var field: some View {
        HStack(spacing: 0) {
            TextField("", text: $query, prompt: Text(verbatim: "Назва, категорія або сума")
                .foregroundStyle(Theme.textMute))
                .focused(focused)
                .font(.subheadline)
                .foregroundStyle(Theme.text)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .submitLabel(.search)
                .onSubmit { focused.wrappedValue = false }
                .accessibilityLabel(Text(verbatim: "Пошук"))
                .padding(.leading, 12)
                .padding(.trailing, query.isEmpty ? 12 : 0)
                .frame(minHeight: 44)
            if !query.isEmpty {
                Button { query = "" } label: {
                    // Значки не ростуть зі шрифтом: ряд закріплений і зʼїв би список.
                    Image(systemName: "xmark.circle.fill")
                        .font(.system(size: 17))
                        .foregroundStyle(Theme.textMute)
                        .frame(width: 44, height: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Text(verbatim: "Очистити пошук"))
            }
        }
        .background(Theme.surface2, in: RoundedRectangle(cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(Theme.border, lineWidth: 1))
    }
}

/// Відбір за назвою: чип стоїть першим, хрестик його знімає.
struct OpsChip {
    let name: String
    let spoken: String
    let drop: () -> Void
}

struct OpsFilters: View {
    @Binding var filter: OpFilter
    let chips: [OpsChip]
    /// Вибір категорії; `nil` — вона вже вибрана, і на цьому місці стоїть її чип.
    let pickCat: (() -> Void)?
    private let all: [(OpFilter, String)] = [(.all, "Усі"), (.out, "Витрати"), (.in, "Надходження"),
                                             (.hold, "Уточнюються")]

    var body: some View {
        // Ряд ширший за вузький екран: вибрана кнопка не лишається за краєм.
        ScrollViewReader { proxy in
            ScrollView(.horizontal) {
                HStack(spacing: 6) {
                    if let pickCat { choose(pickCat) }
                    ForEach(chips, id: \.spoken) { chip($0) }
                    ForEach(all, id: \.1) { value, name in
                        FilterChip(title: name, on: filter == value) { filter = value }.id(value)
                    }
                }
            }
            .scrollIndicators(.hidden)
            // До краю екрана: обрізана на полі кнопка здавалася б зламаною.
            .scrollClipDisabled()
            .defaultScrollAnchor(.leading)
            .onChange(of: filter, initial: true) {
                // «Усі» поруч із чипом: прокрутка до нього сховала б чип.
                if chips.isEmpty || filter != .all { proxy.scrollTo(filter) }
            }
        }
        .padding(.top, 4)
    }

    private func choose(_ open: @escaping () -> Void) -> some View {
        Button(action: open) {
            HStack(spacing: 8) {
                Text(verbatim: "Категорія").font(.subheadline.weight(.semibold))
                Image(systemName: "chevron.down").font(.system(size: 12, weight: .bold))
            }
            .dynamicTypeSize(...DynamicTypeSize.accessibility2)
            .foregroundStyle(Theme.textDim)
            .fixedSize()
            .padding(.horizontal, 15)
            .frame(minHeight: 44)
            .background(Theme.surface, in: Capsule())
            .overlay(Capsule().strokeBorder(Theme.border, lineWidth: 1))
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(verbatim: "Вибрати категорію"))
    }

    private func chip(_ item: OpsChip) -> some View {
        Button(action: item.drop) {
            HStack(spacing: 8) {
                Capped(width: 240) {
                    Text(verbatim: item.name)
                        .font(.subheadline.weight(.semibold))
                        .lineLimit(1)
                }
                Image(systemName: "xmark")
                    .font(.system(size: 12, weight: .bold))
            }
            // Ряд гортається вбік: на найбільших шрифтах один чип зайняв би його весь.
            .dynamicTypeSize(...DynamicTypeSize.accessibility2)
            .foregroundStyle(Theme.bg)
            .fixedSize()
            .padding(.horizontal, 15)
            .frame(minHeight: 44)
            .background(Theme.text, in: Capsule())
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(verbatim: item.spoken))
    }
}
