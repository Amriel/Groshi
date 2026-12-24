import SwiftUI

/// Вміст із рядками, що розгортаються. Згортання внизу сторінки не має зсувати рядки під
/// пальцем, тож після нього сторінка не коротша, ніж було видно. `fold` — обгортка для зміни.
struct FoldRoom<Content: View>: View {
    var spacing: CGFloat = 0
    @ViewBuilder let content: (_ fold: @escaping (() -> Void) -> Void) -> Content
    @Environment(\.accessibilityReduceMotion) private var still
    @State private var seen = Seen()
    @State private var floor: CGFloat = 0

    var body: some View {
        VStack(alignment: .leading, spacing: spacing) {
            content { flip in
                floor = seen.bottom
                withAnimation(still ? nil : .easeInOut(duration: 0.2), flip)
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .frame(maxWidth: .infinity, minHeight: floor, alignment: .top)
        .onGeometryChange(for: CGFloat.self) { $0.bounds(of: .scrollView)?.maxY ?? 0 } action: { seen.bottom = $0 }
    }
}

/// Рядок картки, під яким розгортаються інші.
struct Fold<Rows: View>: View {
    let title: String
    let count: String
    var sum: Sum?
    let open: Bool
    let flip: () -> Void
    @ViewBuilder let rows: () -> Rows

    var body: some View {
        VStack(spacing: 0) {
            Button(action: flip) {
                RowLine(title: title, sub: count, lines: 2) {
                    Arrow(open: open)
                } tail: {
                    if let sum { SumText(sum) }
                }
            }
            .buttonStyle(RowPress())
            .expands(open)
            if open {
                VStack(spacing: 0) { rows() }.transition(.opacity)
            }
        }
    }
}
