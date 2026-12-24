import SwiftUI

extension AppModel {
    func presentPick(_ ledger: Ledger, _ chat: String?) {
        present("pick") { PickSheet(ledger: ledger, chat: chat) }
    }
}

/// Чим відповість Порадник; дотик відкриває вибір. Без `open` — лише підпис: вибирати ще нічого.
struct PickButton: View {
    let text: String
    var open: (() -> Void)?
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        if let open {
            Button(action: open) { label(arrow: true) }
                .buttonStyle(Steady())
                .accessibilityLabel(Text(verbatim: "Модель і effort"))
                .accessibilityValue(Text(verbatim: text))
        } else {
            label(arrow: false)
        }
    }

    private func label(arrow: Bool) -> some View {
        HStack(spacing: 6) {
            Text(verbatim: text).fontWeight(.semibold).lineLimit(size.isAccessibilitySize ? 2 : 1)
            if arrow { Image(systemName: "chevron.down").font(.system(size: 10, weight: .bold)) }
        }
        .font(.footnote)
        .foregroundStyle(Theme.text)
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .background(Theme.surface3, in: RoundedRectangle(cornerRadius: 18))
        // Дотик ширший за вигляд: рядок заввишки 44 розсунув би сторінку.
        .contentShape(Rectangle().inset(by: -8))
    }
}

/// Модель і effort питань з iPhone. Лишається відкритою: зазвичай вибирають обидва.
struct PickSheet: View {
    let ledger: Ledger
    let chat: String?
    @Environment(AppModel.self) private var model

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let desk = model.desk, let pick = desk.pick(ledger, chat) {
                title("Модель")
                models(desk, pick)
                if !pick.efforts.isEmpty { efforts(desk, pick) }
                FootNote(text: pick.efforts.isEmpty ? Self.scope : "\(Self.scope) \(Self.cost)")
                Button { desk.edit { $0.pickMac(ledger: ledger, chat: chat) } } label: {
                    Text(verbatim: pick.mac.map { "Повернути як на Mac: \($0)" } ?? "Зараз усе як на Mac")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(pick.mac == nil ? Theme.textMute : Theme.accentInk)
                        .multilineTextAlignment(.leading)
                        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                        .contentShape(Rectangle())
                }
                .buttonStyle(Steady())
                .disabled(pick.mac == nil)
                .padding(.bottom, 8)
            }
            Button { model.closeSheet() } label: { Text(verbatim: "Готово") }
                .buttonStyle(Quiet())
        }
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
    }

    private static let scope = "Діє лише для питань з iPhone, на Mac нічого не змінюється."
    private static let cost = "Сильніша модель і вищий effort швидше витрачають ліміт."

    private func title(_ text: String) -> some View {
        Text(verbatim: text)
            .font(.title2.weight(.bold))
            .foregroundStyle(Theme.text)
            .accessibilityAddTraits(.isHeader)
    }

    private func models(_ desk: Desk, _ pick: PickView) -> some View {
        Card(fill: Theme.surface2) {
            if let fixed = pick.fixed {
                RowLine(title: fixed, sub: "У цій розмові модель уже не змінити", lines: 2)
            } else {
                Divided(pick.models) { item in
                    ActionLine(title: item.name, sub: item.about, on: item.on) {
                        desk.edit { $0.pickModel(ledger: ledger, chat: chat, id: item.id) }
                    }
                }
            }
        }
        .padding(.top, 14)
        .padding(.bottom, 20)
    }

    /// Рівні, яких вибрана модель не має, лишаються на місці тьмяними: зникаючи, вони зсували б
    /// моделі під пальцем.
    private func efforts(_ desk: Desk, _ pick: PickView) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            title("Effort")
            Text(verbatim: pick.efforts.contains(where: \.fits) ? "Наскільки глибоко модель думає"
                : "Вибрана модель рівнів не має")
                .font(.footnote)
                .foregroundStyle(Theme.textMute)
                .padding(.top, 2)
            Flow(across: 6, down: 6) {
                ForEach(pick.efforts, id: \.id) { item in
                    FilterChip(title: item.name, on: item.on) {
                        desk.edit { $0.pickEffort(ledger: ledger, chat: chat, id: item.id) }
                    }
                    .disabled(!item.fits)
                }
            }
            .padding(.vertical, 14)
        }
    }
}
