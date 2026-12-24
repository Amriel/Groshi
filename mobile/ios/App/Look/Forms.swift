import SwiftUI

// Спільні частини кошторису й рахунку: питання, вибір, рядок повідомлення.

/// Заголовок шторки.
struct SheetTitle: View {
    let title: String
    var sub: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(verbatim: title)
                .font(.title2.weight(.bold))
                .dynamicTypeSize(...DynamicTypeSize.accessibility2)
                .foregroundStyle(Theme.text)
                .accessibilityAddTraits(.isHeader)
            if let sub {
                Text(verbatim: sub).font(.footnote).foregroundStyle(Theme.textMute)
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .padding(.bottom, 14)
    }
}

extension AppModel {
    /// Перепитати перед тим, чого вже не повернути. `back` — куди веде «ні»; без нього
    /// шторка просто закривається.
    func ask(_ title: String, _ text: String, yes: String, no: String, danger: Bool = false,
             back: (@MainActor () -> Void)? = nil, act: @escaping @MainActor () -> Void)
    {
        present("ask") { [unowned self] in
            VStack(alignment: .leading, spacing: 10) {
                SheetTitle(title: title, sub: text).padding(.bottom, -6)
                Button { back?() ?? self.closeSheet() } label: { Text(verbatim: no) }.buttonStyle(Quiet())
                let go = { @MainActor in
                    self.closeSheet()
                    act()
                }
                if danger {
                    Button(action: go) { Text(verbatim: yes) }.buttonStyle(Danger())
                } else {
                    Button(action: go) { Text(verbatim: yes) }.buttonStyle(Main())
                }
            }
        }
    }
}

/// Відповідь Mac чи причина відмови над нижньою кнопкою. Місце є завжди: інакше кнопка
/// підстрибнула б під пальцем.
struct NoticeLine: View {
    let text: Phrase?
    var good = false
    /// Коли сказати нічого: «на Mac зараз 1 102 $», «чому не можна».
    var rest: Phrase?
    @Environment(\.hideSums) private var hidden

    var body: some View {
        let shown = text ?? rest
        // Місце під два рядки, а сам текст — посередині: притиснутий до верху одинокий рядок
        // висів би окремо від кнопки.
        Text(verbatim: " ")
            .lineLimit(2, reservesSpace: true)
            .frame(maxWidth: .infinity)
            .overlay {
                Text(verbatim: shown.map { hidden ? $0.hidden : $0.text } ?? "")
                    .monospacedDigit()
                    .foregroundStyle(text == nil ? Theme.textMute : good ? Theme.success : Theme.warn)
                    .multilineTextAlignment(.center)
                    .lineLimit(2)
                    .minimumScaleFactor(0.7)
            }
            .font(.footnote)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(Text(verbatim: shown.map { hidden ? $0.hidden : $0.text } ?? ""))
            .accessibilityHidden(shown == nil)
            // Голосом повідомлення саме не прочитається: курсор стоїть на кнопці.
            .onChange(of: text) { _, new in
                if let new { AccessibilityNotification.Announcement(hidden ? new.hidden : new.text).post() }
            }
    }
}

/// Рядок картки, який відкриває вибір: дата, реквізити, валюта. Поряд із `FieldLine`
/// виглядає так само, тільки замість поля — стрілка.
struct PickLine: View {
    let label: String
    let value: String
    var error: String?
    var locked = false
    let open: () -> Void
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        Button(action: open) {
            HStack(spacing: 8) {
                VStack(alignment: .leading, spacing: 3) {
                    TitleAmount(stacked: size.isAccessibilitySize) {
                        Text(verbatim: label)
                            .font(.subheadline)
                            .foregroundStyle(Theme.textDim)
                        Text(verbatim: value)
                            .font(.subheadline.weight(.medium))
                            .monospacedDigit()
                            .foregroundStyle(locked ? Theme.textDim : Theme.text)
                            .multilineTextAlignment(size.isAccessibilitySize ? .leading : .trailing)
                    }
                    if let error {
                        Text(verbatim: error).font(.footnote).foregroundStyle(Theme.danger)
                    }
                }
                .fixedSize(horizontal: false, vertical: true)
                if !locked { Arrow(open: false) }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 11)
            .frame(maxWidth: .infinity, minHeight: 50, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .disabled(locked)
        .accessibilityElement(children: .combine)
    }
}

/// Рядок шторки з дією чи вибором; галочка — вибране зараз.
struct ActionLine: View {
    let title: String
    var sub: String?
    var slot: UInt8?
    var on = false
    var danger = false
    let act: () -> Void

    var body: some View {
        Button(action: act) {
            HStack(spacing: 12) {
                if let slot { CatDot(slot: slot) }
                VStack(alignment: .leading, spacing: 1) {
                    Text(verbatim: title)
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(danger ? Theme.danger : Theme.text)
                    if let sub { Text(verbatim: sub).font(.footnote).foregroundStyle(Theme.textMute) }
                }
                .multilineTextAlignment(.leading)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
                Image(systemName: "checkmark")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(Theme.accentInk)
                    .opacity(on ? 1 : 0)
                    .accessibilityHidden(true)
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity, minHeight: 50, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

/// Вибір одного з кількох рівними частинами; на великому шрифті — стовпчиком.
struct Segments<Item: Hashable>: View {
    let items: [Item]
    let selected: Item
    let title: (Item) -> String
    /// Пʼять коротких назв в один ряд; на великому шрифті — у два, а не стовпчиком.
    var small = false
    let pick: (Item) -> Void
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        Group {
            if small, size > .xxLarge {
                VStack(spacing: 2) {
                    HStack(spacing: 2) { choices(items.prefix((items.count + 1) / 2)) }
                    HStack(spacing: 2) { choices(items.suffix(items.count / 2)) }
                }
                .dynamicTypeSize(...DynamicTypeSize.accessibility2)
            } else if size.isAccessibilitySize {
                VStack(spacing: 2) { choices(items[...]) }
            } else {
                HStack(spacing: 2) { choices(items[...]) }
            }
        }
        .padding(6)
    }

    private func choices(_ items: ArraySlice<Item>) -> some View {
        ForEach(items, id: \.self) { item in
            Button { pick(item) } label: {
                Text(verbatim: title(item))
                    .font((small ? Font.footnote : .subheadline).weight(.semibold))
                    .multilineTextAlignment(.center)
                    .lineLimit(small ? 1 : nil)
                    .minimumScaleFactor(small ? 0.7 : 1)
                    .foregroundStyle(selected == item ? Theme.text : Theme.textDim)
                    .frame(maxWidth: .infinity, minHeight: 44)
                    .background(selected == item ? Theme.surface : .clear, in: RoundedRectangle(cornerRadius: 12))
                    .overlay(RoundedRectangle(cornerRadius: 12)
                        .stroke(selected == item ? Theme.border : .clear, lineWidth: 1))
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityAddTraits(selected == item ? .isSelected : [])
        }
    }
}
