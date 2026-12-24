import SwiftUI

/// Назва й сума. Судити за ідеальною шириною не можна: довга назва вигнала б
/// суму під себе, хоча могла скоротитися. Тож назві гарантуємо лише частину
/// рядка, а сума спершу зменшується до 0.7 і тільки потім іде під назву.
struct TitleAmount: Layout {
    var stacked = false
    var spacing: CGFloat = 12
    private let titleShare: CGFloat = 0.42
    private let smallest: CGFloat = 0.7

    private struct Plan {
        var title: CGFloat
        var amount: CGFloat
        var below: Bool
    }

    private func plan(_ width: CGFloat, _ subviews: Subviews) -> Plan {
        guard subviews.count > 1 else { return Plan(title: width, amount: 0, below: false) }
        let title = subviews[0].sizeThatFits(.unspecified).width
        let amount = subviews[1].sizeThatFits(.unspecified).width
        let room = width - spacing - min(title, width * titleShare)
        if !stacked && amount * smallest <= room {
            let taken = min(amount, room)
            return Plan(title: width - spacing - taken, amount: taken, below: false)
        }
        return Plan(title: width, amount: width, below: true)
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.replacingUnspecifiedDimensions().width
        let plan = plan(width, subviews)
        let first = subviews.first?.sizeThatFits(ProposedViewSize(width: plan.title, height: nil)).height ?? 0
        guard subviews.count > 1 else { return CGSize(width: width, height: first) }
        let second = subviews[1].sizeThatFits(ProposedViewSize(width: plan.amount, height: nil)).height
        return CGSize(width: width, height: plan.below ? first + 4 + second : max(first, second))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let plan = plan(bounds.width, subviews)
        guard let title = subviews.first else { return }
        let titleSize = ProposedViewSize(width: plan.title, height: nil)
        if plan.below {
            title.place(at: bounds.origin, anchor: .topLeading, proposal: titleSize)
            if subviews.count > 1 {
                let y = bounds.minY + title.sizeThatFits(titleSize).height + 4
                subviews[1].place(at: CGPoint(x: bounds.minX, y: y), anchor: .topLeading,
                                  proposal: ProposedViewSize(width: plan.amount, height: nil))
            }
        } else {
            title.place(at: CGPoint(x: bounds.minX, y: bounds.midY), anchor: .leading, proposal: titleSize)
            if subviews.count > 1 {
                subviews[1].place(at: CGPoint(x: bounds.maxX, y: bounds.midY), anchor: .trailing,
                                  proposal: ProposedViewSize(width: plan.amount, height: nil))
            }
        }
    }
}

/// Дві колонки, а коли суми не вміщаються навіть зменшеними — одна.
struct Columns: Layout {
    var spacing: CGFloat = 16

    private func single(_ width: CGFloat, _ subviews: Subviews) -> Bool {
        let column = (width - spacing) / 2
        return subviews.contains { $0.sizeThatFits(.unspecified).width * 0.7 > column }
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.replacingUnspecifiedDimensions().width
        let one = single(width, subviews)
        let each = ProposedViewSize(width: one ? width : (width - spacing) / 2, height: nil)
        let heights = subviews.map { $0.sizeThatFits(each).height }
        let height = one ? heights.reduce(0, +) + 10 * CGFloat(max(0, heights.count - 1)) : heights.max() ?? 0
        return CGSize(width: width, height: height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let one = single(bounds.width, subviews)
        let width = one ? bounds.width : (bounds.width - spacing) / 2
        let each = ProposedViewSize(width: width, height: nil)
        var point = bounds.origin
        for view in subviews {
            view.place(at: point, anchor: .topLeading, proposal: each)
            if one {
                point.y += view.sizeThatFits(each).height + 10
            } else {
                point.x += width + spacing
            }
        }
    }
}

/// Рядки з перенесенням, як `flex-wrap` у прототипі.
struct Flow: Layout {
    var across: CGFloat = 18
    var down: CGFloat = 6

    private func arrange(_ width: CGFloat, _ subviews: Subviews) -> (points: [CGPoint], height: CGFloat) {
        var points: [CGPoint] = []
        var x: CGFloat = 0, y: CGFloat = 0, line: CGFloat = 0
        for view in subviews {
            let size = view.sizeThatFits(ProposedViewSize(width: width, height: nil))
            if x > 0 && x + size.width > width {
                x = 0
                y += line + down
                line = 0
            }
            points.append(CGPoint(x: x, y: y))
            x += size.width + across
            line = max(line, size.height)
        }
        return (points, y + line)
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.replacingUnspecifiedDimensions().width
        return CGSize(width: width, height: arrange(width, subviews).height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (view, point) in zip(subviews, arrange(bounds.width, subviews).points) {
            view.place(at: CGPoint(x: bounds.minX + point.x, y: bounds.minY + point.y), anchor: .topLeading,
                       proposal: ProposedViewSize(width: bounds.width, height: nil))
        }
    }
}

/// Коротший місяць чи період не має зменшувати сторінку: внизу вона підʼїхала б.
struct KeepsHeight: ViewModifier {
    @State private var tallest: CGFloat = 0
    @Environment(\.dynamicTypeSize) private var size

    func body(content: Content) -> some View {
        content
            .fixedSize(horizontal: false, vertical: true)
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { tallest = max(tallest, $0) }
            .frame(minHeight: tallest, alignment: .top)
            .onChange(of: size) { tallest = 0 }
    }
}

/// Не ширше за межу: у горизонтальному ряду довга назва інакше не обрізалась би.
struct Capped: Layout {
    let width: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        subviews.first?.sizeThatFits(ProposedViewSize(width: width, height: nil)) ?? .zero
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews.first?.place(at: bounds.origin, proposal: ProposedViewSize(width: bounds.width, height: nil))
    }
}
