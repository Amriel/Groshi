import SwiftUI
import UIKit

/// Сторінка поверх вкладок. Лише ключ: дані екран щоразу бере з моста.
enum Page: Equatable {
    case estimate(String), invoice(String)
    case asset(String), port(PortPage), fop
    /// Розмова з Порадником; `nil` — нова, номера якій Mac ще не дав.
    case chat(String?)
}

/// Шапка сторінки: назад, назва з підписом і, коли є, ще дії.
struct PageBar: View {
    let title: String
    /// Порожній рядок теж тримає місце.
    var sub: String?
    let back: () -> Void
    var more: (() -> Void)?

    var body: some View {
        HStack(spacing: 0) {
            round("chevron.left", "Назад", action: back)
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: title)
                    .font(.headline)
                    .foregroundStyle(Theme.text)
                    .accessibilityAddTraits(.isHeader)
                if let sub {
                    Text(verbatim: sub.isEmpty ? " " : sub)
                        .font(.footnote)
                        .foregroundStyle(Theme.textMute)
                        .accessibilityHidden(sub.isEmpty)
                }
            }
            .lineLimit(1)
            .frame(maxWidth: .infinity, alignment: .leading)
            if let more { round("ellipsis", "Дії з проєктом", action: more) }
        }
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
        .padding(.horizontal, 4)
        .padding(.top, 4)
        .padding(.bottom, 8)
    }

    private func round(_ icon: String, _ label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.system(size: 18, weight: .semibold))
                .foregroundStyle(Theme.textDim)
                .frame(width: 44, height: 44)
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(verbatim: label))
    }
}

/// Довгий вміст із клавіатурою: шапка й низ стоять, рухається середина. Шторка тут
/// не годиться: клавіатура забрала б її майже всю.
struct PageFrame<Head: View, Middle: View, Foot: View>: View {
    let title: String
    var sub: String?
    let back: () -> Void
    var more: (() -> Void)?
    @ViewBuilder var head: Head
    @ViewBuilder var middle: Middle
    /// `EmptyView` — сторінка лише для перегляду: низу немає зовсім.
    @ViewBuilder var foot: Foot
    /// Клавіатура на екрані: тоді замість низу — «Готово», бо цифрова сама не ховається,
    /// а низ разом із ціною не лишив би місця полям.
    @State private var typing = false
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        VStack(spacing: 0) {
            VStack(spacing: 0) {
                // У кошторисі підпис є завжди: інакше ціна під ним зсувалася б.
                PageBar(title: title, sub: sub ?? (Foot.self == EmptyView.self ? nil : ""), back: back, more: more)
                head
                    .padding(.horizontal, 16)
                    .padding(.bottom, 10)
                    // Закріплене не росте без кінця: інакше під ним не лишилось би місця для полів.
                    .dynamicTypeSize(...DynamicTypeSize.accessibility2)
            }
            // Закриває вміст, що їде під шапку. Не `clipped()`: той різав і знизу,
            // і сторінка без кнопок кінчалася рівною смугою над самим краєм екрана.
            .background(Theme.bg.ignoresSafeArea(edges: .top))
            .zIndex(1)
            FieldScroll {
                VStack(alignment: .leading, spacing: 0) { middle }
                    .padding(EdgeInsets(top: 4, leading: 16, bottom: 24, trailing: 16))
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .scrollDismissesKeyboard(.interactively)
            .scrollEdgeEffectHidden(true)
            if typing || Foot.self != EmptyView.self { bottom }
        }
        .background(Theme.bg.ignoresSafeArea())
        // Поступається графікам і рядам, що самі їздять убік.
        .gesture(SideSwipe(yields: true) { right in right } act: { _ in back() })
        .accessibilityElement(children: .contain)
        .accessibilityAction(.escape, back)
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillShowNotification)) { _ in
            typing = true
        }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) { _ in
            typing = false
        }
    }

    private func stopTyping() {
        UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
    }

    private var bottom: some View {
        Group {
            if typing {
                Button(action: stopTyping) { Text(verbatim: "Готово") }.buttonStyle(Quiet())
            } else {
                foot
            }
        }
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
        .padding(EdgeInsets(top: 8, leading: 16, bottom: 8, trailing: 16))
        .frame(maxWidth: .infinity)
        .background { Theme.surface.ignoresSafeArea(edges: .bottom) }
        .overlay(alignment: .top) { Rule() }
    }
}
