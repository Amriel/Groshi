import SwiftUI

/// Гортання екрана: потяг униз оновлює.
struct ScreenScroll<Content: View>: View {
    @ViewBuilder var content: Content
    @Environment(AppModel.self) private var model
    @Environment(\.rehearsal) private var rehearsal

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) { content }
                .padding(EdgeInsets(top: 12, leading: 16, bottom: 28, trailing: 16))
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .scrollIndicators(.hidden)
        .defaultScrollAnchor(rehearsal.scrollEnd ? .bottom : nil)
        .refreshable { await model.refresh() }
        // Без системного розмиття під смугою стану.
        .scrollEdgeEffectHidden(true)
        .clipped()
        .background(Theme.bg)
    }
}

/// Назва екрана, валюта, око, шестерня й вік даних.
struct ScreenHead: View {
    let title: String
    var fresh: Fresh?
    @Environment(AppModel.self) private var model
    @Environment(\.shownNote) private var note

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 4) {
                Text(verbatim: title)
                    .font(.title.weight(.bold))
                    .foregroundStyle(Theme.text)
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
                    .accessibilityAddTraits(.isHeader)
                    .frame(maxWidth: .infinity, alignment: .leading)
                currency
                round("i-eye", model.hideSums ? "Показати суми" : "Сховати суми",
                      model.hideSums ? Theme.accentInk : Theme.textDim) { model.hideSums.toggle() }
                round("i-gear", "Налаштування", Theme.textDim) { model.presentSettings() }
            }
            if let fresh {
                Button { model.presentSettings() } label: {
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        CatDot(fresh.warn ? Theme.warn : Theme.success)
                            .alignmentGuide(.firstTextBaseline) { $0[.bottom] + 1 }
                        Text(verbatim: fresh.text)
                            .font(.footnote)
                            .monospacedDigit()
                            .multilineTextAlignment(.leading)
                            .foregroundStyle(fresh.warn ? Theme.warn : Theme.textMute)
                    }
                    .frame(minHeight: 32)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityHint(Text(verbatim: "Відкриває налаштування"))
            }
            // Те, чого немає в рядку віку: копію не записано, стара апка.
            if let note, fresh?.text.hasPrefix(note) != true {
                Text(verbatim: note)
                    .font(.footnote)
                    .foregroundStyle(Theme.textDim)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(.bottom, 14)
    }

    /// Знак замість іконки; дотик — наступна валюта.
    @ViewBuilder private var currency: some View {
        let list = model.ledger?.currencies() ?? []
        if list.count > 1, let now = list.first(where: { $0.code == model.ledger?.shown() }) {
            round("Валюта: \(now.name)", action: model.nextCurrency) {
                // Кегль сталий, як в іконок: знак не має міняти ширину кнопки.
                Text(verbatim: now.sign)
                    .font(.system(size: 21, weight: .semibold))
                    .foregroundStyle(Theme.textDim)
                    .lineLimit(1)
                    .minimumScaleFactor(0.5)
            }
            .accessibilityHint(Text(verbatim: "Показує суми в іншій валюті"))
        }
    }

    private func round(_ icon: String, _ label: String, _ ink: Color, action: @escaping () -> Void) -> some View {
        round(label, action: action) { Icon(name: icon).foregroundStyle(ink) }
    }

    private func round(_ label: String, action: @escaping () -> Void, @ViewBuilder face: () -> some View) -> some View {
        Button(action: action) {
            face()
                .frame(width: 44, height: 44)
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(verbatim: label))
    }
}
