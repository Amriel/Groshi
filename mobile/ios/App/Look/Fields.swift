import SwiftUI
import UIKit

extension EnvironmentValues {
    /// Показати рядок поля цілим; назву дає `FieldLine`.
    @Entry var reveal: @MainActor (String) -> Void = { _ in }
}

/// Прокрутка з полями. Сама система піднімає над клавіатурою лише курсор: низ рядка й
/// помилка під ним лишалися під кнопкою.
struct FieldScroll<Content: View>: View {
    @ViewBuilder var content: Content
    @State private var field: String?
    @State private var typing = false
    @Environment(\.rehearsal) private var rehearsal
    @Environment(\.accessibilityReduceMotion) private var still

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView { content }
                .environment(\.reveal) { name in
                    field = name
                    if typing { show(proxy) }
                }
                .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardDidShowNotification)) { _ in
                    typing = true
                    show(proxy)
                }
                .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) { _ in
                    typing = false
                }
        }
        .scrollIndicators(.hidden)
        .defaultScrollAnchor(rehearsal.scrollEnd ? .bottom : nil)
    }

    private func show(_ proxy: ScrollViewProxy) {
        guard let field else { return }
        // Після розкладки: помилка щойно зʼявилась і своєї висоти ще не має.
        Task { withAnimation(still ? nil : .snappy(duration: 0.2)) { proxy.scrollTo(field) } }
    }
}

/// Поле картки: підпис і значення. Текст, помилку й «не правиться» дає міст, тут
/// лише введення. Висота рядка від набору не міняється.
struct FieldLine: View {
    enum Kind {
        /// Назва, адреса: підпис над значенням.
        case text
        /// Примітка на кілька рядків: «новий рядок» на клавіатурі тут справді новий рядок.
        case lines
        case number
        /// Сума чи ставка: під «оком» видно лише поле з курсором, бо правити
        /// наосліп не можна.
        case money

        var words: Bool { self == .text || self == .lines }
    }

    let label: String
    let field: FieldView
    var kind = Kind.text
    /// «$», «%», «₴» після числа.
    var unit: String?
    /// Знижка: на цифровій клавіатурі мінуса немає.
    var signed = false
    /// Курсор одразу тут: щойно доданий рядок.
    var start = false
    var focus: ((Bool) -> Void)?
    let set: (String) -> Void
    @FocusState private var focused: Bool
    @Environment(\.reveal) private var reveal
    @Environment(\.hideSums) private var hidden
    @Environment(\.dynamicTypeSize) private var size

    private var covered: Bool { hidden && kind == .money && !focused }
    private var stacked: Bool { kind.words || size.isAccessibilitySize }

    var body: some View {
        let layout = stacked ? AnyLayout(VStackLayout(alignment: .leading, spacing: 2))
            : AnyLayout(HStackLayout(alignment: .firstTextBaseline, spacing: 12))
        VStack(alignment: .leading, spacing: 3) {
            layout {
                // Великим шрифтом «₴ за 1 $» праворуч від числа ламалось би на два рядки.
                Text(verbatim: [label, stacked ? unit : nil].compactMap(\.self).joined(separator: ", "))
                    .font(stacked ? .footnote : .subheadline)
                    .foregroundStyle(stacked ? Theme.textMute : Theme.textDim)
                    .fixedSize(horizontal: !stacked, vertical: true)
                    .accessibilityHidden(true)
                value
            }
            if let error = field.error {
                Text(verbatim: error)
                    .font(.footnote)
                    .foregroundStyle(Theme.danger)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 11)
        .frame(maxWidth: .infinity, minHeight: 50, alignment: .leading)
        .contentShape(Rectangle())
        // Влучити можна будь-де в рядку, а не лише в саме значення.
        .onTapGesture { if !field.locked { focused = true } }
        .onChange(of: focused) {
            focus?(focused)
            if focused { reveal(label) }
            guard focused, !kind.words else { return }
            // Число здебільшого набирають наново; без виділення «3» після нуля давало б «03».
            // Не через `selection:` поля: місце курсора лишалося б від старого тексту, коли
            // текст міняє міст. На крок пізніше: дотик сам ставить курсор.
            Task {
                UIApplication.shared.sendAction(#selector(UIResponder.selectAll(_:)), to: nil, from: nil, for: nil)
            }
        }
        .onChange(of: field.error) { if focused { reveal(label) } }
        .id(label)
        .task { if start { focused = true } }
    }

    /// Поле з переносом ставить «новий рядок» замість «Готово» на клавіатурі. Розриви,
    /// що вже є в адресі з Mac, лишаються.
    private func typed(_ text: String) {
        if kind == .lines {
            if text != field.text { set(text) }
            return
        }
        let breaks = { (text: String) in text.count { $0.isNewline } }
        let had = breaks(field.text)
        if breaks(text) > had, text.count == field.text.count + 1 { return focused = false }
        let line = had == 0 ? text.replacing("\n", with: " ") : text
        if line != field.text { set(line) }
    }

    private var value: some View {
        HStack(alignment: .firstTextBaseline, spacing: 4) {
            Group {
                if field.locked {
                    Text(verbatim: field.text.isEmpty ? "—" : field.text)
                        .lineLimit(kind.words ? nil : 1)
                        .fixedSize(horizontal: false, vertical: kind.words)
                } else {
                    // Довга назва чи адреса переноситься: в один рядок її кінця не видно.
                    TextField("", text: Binding(get: { field.text }, set: typed),
                              prompt: Text(verbatim: kind.words ? "Не вказано" : "0")
                                  .foregroundStyle(Theme.textMute),
                              axis: kind.words ? .vertical : .horizontal)
                        .modifier(Roomy(on: kind == .lines))
                        .focused($focused)
                        .keyboardType(kind.words ? .default : signed ? .numbersAndPunctuation : .decimalPad)
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(kind.words ? .sentences : .never)
                        .submitLabel(kind == .lines ? .return : .done)
                }
            }
            .monospacedDigit()
            .foregroundStyle(covered ? .clear : field.locked ? Theme.textDim : Theme.text)
            .overlay(alignment: stacked ? .leading : .trailing) {
                if covered { Text(verbatim: "••••").foregroundStyle(Theme.text).allowsHitTesting(false) }
            }
            .accessibilityLabel(Text(verbatim: label))
            .accessibilityValue(Text(verbatim: covered ? hiddenSpoken() : field.text))
            if let unit, !stacked {
                Text(verbatim: unit).foregroundStyle(Theme.textMute).accessibilityHidden(true)
            }
        }
        .font(.subheadline.weight(.medium))
        .multilineTextAlignment(stacked ? .leading : .trailing)
        .frame(maxWidth: .infinity, alignment: stacked ? .leading : .trailing)
    }
}

/// Місце під примітку одразу на кілька рядків: інакше шторка росла б із кожним новим.
private struct Roomy: ViewModifier {
    let on: Bool

    func body(content: Content) -> some View {
        if on { content.lineLimit(4...12) } else { content }
    }
}
