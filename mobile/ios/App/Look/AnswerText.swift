import SwiftUI

// Відповідь Порадника: готові блоки з моста. Розмітки тут уже немає, а посилань і картинок
// міст не віддає зовсім.

struct AnswerText: View {
    let blocks: [TextBlock]
    @Environment(\.hideSums) private var hidden

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            // За місцем, а не за вмістом: абзац, що росте, лишається тим самим.
            ForEach(blocks.indices, id: \.self) { block(blocks[$0]) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder private func block(_ block: TextBlock) -> some View {
        switch block {
        case .head(let runs, let big):
            line(runs, big ? .title3 : .headline, .bold).padding(.top, 6).accessibilityAddTraits(.isHeader)
        case .text(let runs):
            line(runs)
        case .item(let mark, let runs):
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(verbatim: mark).monospacedDigit().foregroundStyle(Theme.textDim).frame(minWidth: 16, alignment: .leading)
                line(runs)
            }
            // Пункти одного списку стоять щільніше за абзаци.
            .padding(.vertical, -2)
            .accessibilityElement(children: .combine)
        case .table(let head, let rows):
            AnswerTable(head: head, rows: rows)
        case .code(let text, let hiddenText):
            Card(padding: 14) {
                Text(verbatim: hidden ? hiddenText : text)
                    .font(.footnote.monospaced())
                    .foregroundStyle(Theme.text)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private func line(_ runs: [Run], _ font: Font = .body, _ weight: Font.Weight = .regular) -> some View {
        Text(runs.styled(hidden, font, weight))
            .foregroundStyle(Theme.text)
            .lineSpacing(3)
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityLabel(Text(verbatim: runs.voiced(hidden)))
    }
}

extension [Run] {
    func styled(_ hidden: Bool, _ font: Font, _ weight: Font.Weight = .regular) -> AttributedString {
        reduce(into: AttributedString()) { whole, run in
            var part = AttributedString(hidden ? run.hidden : run.text)
            let face = run.code ? font.monospaced() : font
            part.font = face.weight(run.bold ? .semibold : weight).monospacedDigit()
            whole += part
        }
    }

    func voiced(_ hidden: Bool) -> String {
        (hidden ? map(\.hidden) : map(\.text)).joined().voiced
    }
}

extension String {
    /// Крапки під «оком» голосом нічого не кажуть: ціле число стає одним словом.
    var voiced: String {
        replacing(/•([•.,\s\u{00A0}\u{202F}]*•)?/, with: hiddenSpoken()).replacing("−", with: "мінус ")
    }

    /// Набране тут-таки, на телефоні: міст готує лише те, що прийшло з Mac.
    func covered(_ hidden: Bool) -> String {
        hidden ? String(map { $0.isNumber ? "•" : $0 }) : self
    }
}

private struct AnswerTable: View {
    let head: [Cell]
    let rows: [[Cell]]
    @State private var room: CGFloat = 0
    @Environment(\.hideSums) private var hidden

    var body: some View {
        ScrollView(.horizontal) {
            TableGrid(room: room, numbers: numbers) {
                cells(head, .footnote, Theme.textMute, nil)
                ForEach(rows.indices, id: \.self) { index in
                    Rule()
                    cells(rows[index], .subheadline, Theme.text, spoken(rows[index]))
                }
            }
        }
        .scrollIndicators(.hidden)
        .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { room = $0 }
    }

    private var numbers: [Bool] {
        head.indices.map { column in
            !rows.isEmpty && rows.allSatisfy { !$0.indices.contains(column) || $0[column].number || $0[column].runs.isEmpty }
        }
    }

    private func cells(_ row: [Cell], _ font: Font, _ ink: Color, _ spoken: String?) -> some View {
        ForEach(head.indices, id: \.self) { column in
            let runs = row.indices.contains(column) ? row[column].runs : []
            Text(runs.styled(hidden, font))
                .foregroundStyle(ink)
                .multilineTextAlignment(numbers[column] ? .trailing : .leading)
                .padding(.vertical, 9)
                // Рядок голосом — одним елементом, із назвами стовпців.
                .accessibilityLabel(Text(verbatim: spoken ?? ""))
                .accessibilityHidden(spoken == nil || column > 0)
        }
    }

    private func spoken(_ row: [Cell]) -> String {
        zip(head, row).map { name, cell in
            [name.runs.voiced(hidden), cell.runs.voiced(hidden)].filter { !$0.isEmpty }.joined(separator: ": ")
        }
        .joined(separator: ", ")
    }
}

/// Стовпці за вмістом: числа цілі, тіснота дістається словам. Не вміщається й так — таблиця
/// ширша за екран і гортається вбік. Між рядками — лінія, окремим елементом.
struct TableGrid: Layout {
    let room: CGFloat
    let numbers: [Bool]
    private let gap: CGFloat = 16
    private let narrowest: CGFloat = 84

    private struct Plan {
        var widths: [CGFloat]
        var heights: [CGFloat]
        var width: CGFloat
    }

    private func plan(_ subviews: Subviews) -> Plan {
        let columns = numbers.count
        guard columns > 0 else { return Plan(widths: [], heights: [], width: room) }
        let rows = stride(from: 0, to: subviews.count, by: columns + 1).map { Array(subviews[$0..<min($0 + columns, subviews.count)]) }
        var widths = numbers.indices.map { column in
            rows.map { $0[column].sizeThatFits(.unspecified).width.rounded(.up) }.max() ?? 0
        }
        let gaps = gap * CGFloat(columns - 1)
        let over = widths.reduce(gaps, +) - room
        if over > 0 {
            let give = numbers.indices.map { numbers[$0] ? 0 : max(0, widths[$0] - narrowest) }
            let all = give.reduce(0, +)
            if all > 0 { for column in widths.indices { widths[column] -= give[column] * min(1, over / all) } }
        } else {
            widths[0] -= over
        }
        let heights = rows.map { row in
            zip(row, widths).map { $0.sizeThatFits(ProposedViewSize(width: $1, height: nil)).height }.max() ?? 0
        }
        return Plan(widths: widths, heights: heights, width: widths.reduce(gaps, +))
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let plan = plan(subviews)
        return CGSize(width: plan.width, height: plan.heights.reduce(CGFloat(max(0, plan.heights.count - 1)), +))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let plan = plan(subviews)
        var at = 0
        var y = bounds.minY
        for height in plan.heights {
            var x = bounds.minX
            for (width, number) in zip(plan.widths, numbers) {
                subviews[at].place(at: CGPoint(x: number ? x + width : x, y: y), anchor: number ? .topTrailing : .topLeading,
                                   proposal: ProposedViewSize(width: width, height: nil))
                x += width + gap
                at += 1
            }
            y += height
            guard at < subviews.count else { return }
            subviews[at].place(at: CGPoint(x: bounds.minX, y: y), proposal: ProposedViewSize(width: plan.width, height: 1))
            y += 1
            at += 1
        }
    }
}
