import SwiftUI

// Частини повноекранних станів: замок, підключення, відʼєднання, «даних немає».

/// Замок, підключення, відʼєднання: вміст посередині, кнопки внизу.
struct FullScreen<Middle: View, Bottom: View>: View {
    @ViewBuilder var middle: Middle
    @ViewBuilder var bottom: Bottom
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        GeometryReader { space in
            ScrollView {
                VStack(spacing: 0) {
                    Spacer(minLength: 0)
                    VStack(spacing: 14) { middle }
                        .multilineTextAlignment(.center)
                    Spacer(minLength: 24)
                    VStack(spacing: 10) { bottom }
                }
                .padding(.vertical, 32)
                .padding(.horizontal, size.isAccessibilitySize ? 16 : 24)
                .frame(maxWidth: .infinity, minHeight: space.size.height)
            }
            .scrollBounceBehavior(.basedOnSize)
            .scrollIndicators(.hidden)
        }
        .background(Theme.bg.ignoresSafeArea())
    }
}

/// Заголовок і пояснення повноекранного стану.
struct FullTitle: View {
    let title: String
    var text: String?
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        Text(verbatim: title)
            .font(.title.weight(.bold))
            // На найбільших шрифтах великий заголовок рвав би слова посередині.
            .dynamicTypeSize(...DynamicTypeSize.accessibility2)
            .foregroundStyle(Theme.text)
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityAddTraits(.isHeader)
        if let text {
            Text(verbatim: text)
                .font(.body)
                .foregroundStyle(Theme.textDim)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: size.isAccessibilitySize ? .infinity : 300)
        }
    }
}

/// Застереження на повноекранному стані.
struct NoteText: View {
    let text: String?

    var body: some View {
        if let text {
            Text(verbatim: text)
                .font(.subheadline)
                .foregroundStyle(Theme.warn)
                .multilineTextAlignment(.center)
                .fixedSize(horizontal: false, vertical: true)
        }
    }
}
