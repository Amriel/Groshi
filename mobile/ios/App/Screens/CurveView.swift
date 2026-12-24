import SwiftUI

/// Лінія «Інвестицій»: палець, затриманий на ній, показує день. Підпис стоїть над
/// графіком, бо під пальцем його не видно, і має сталу висоту.
struct CurveView: View {
    let ledger: Ledger
    let now: Int64
    let of: CurveOf
    let curve: Curve
    var height: CGFloat = 132
    @State private var at: Int?
    @State private var width: CGFloat = 0
    @Environment(\.rehearsal) private var rehearsal
    @Environment(\.hideSums) private var hidden

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            label
            plot
            HStack {
                Text(verbatim: curve.from)
                Spacer()
                Text(verbatim: curve.to)
            }
            .font(.caption)
            .monospacedDigit()
            // Дві дати мають стати в один рядок: зламані, вони не читаються.
            .lineLimit(1)
            .dynamicTypeSize(...DynamicTypeSize.accessibility1)
            .foregroundStyle(Theme.textMute)
            .padding(.top, 4)
            .accessibilityHidden(true)
            legend
        }
        .onChange(of: of) { at = nil }
        // Після оновлення точок може стати менше.
        .onChange(of: curve.dots.count) { at = nil }
        .onAppear { if let pick = rehearsal.pick { at = min(pick, curve.dots.count - 1) } }
    }

    private func point(_ at: Int) -> CurvePoint? {
        UInt32(exactly: at).flatMap { ledger.curvePoint(now: now, of: of, at: $0) }
    }

    private var ink: Color {
        switch curve.tone {
        case .good: Theme.success
        case .bad: Theme.danger
        case .plain: Theme.slot(1)
        }
    }

    // MARK: - Підпис

    private var label: some View {
        let shown = point(at ?? curve.dots.count - 1)
        return VStack(alignment: .leading, spacing: 1) {
            HStack(alignment: .firstTextBaseline, spacing: 12) {
                Text(verbatim: shown?.title ?? "")
                    .font(.subheadline)
                    .monospacedDigit()
                    .foregroundStyle(Theme.textDim)
                Spacer(minLength: 0)
                if let sum = shown?.sum {
                    SumText(sum).font(.headline).foregroundStyle(Theme.text)
                }
            }
            Group {
                if at != nil {
                    // Пробіл тримає рядок: графік під ним не має смикнутися.
                    let note = shown?.note
                    Text(verbatim: (hidden ? note?.hidden : note?.text) ?? " ")
                } else {
                    Text(verbatim: "Затримайте палець на лінії, щоб роздивитися")
                }
            }
            .font(.footnote)
            .foregroundStyle(Theme.textMute)
        }
        .lineLimit(1)
        .minimumScaleFactor(0.6)
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
        .padding(.bottom, 8)
        .accessibilityHidden(true)
    }

    // MARK: - Малюнок

    /// Запас згори й знизу: товста лінія й крапки не зрізаються.
    private func place(_ x: Double, _ y: Double) -> CGPoint {
        CGPoint(x: x * width, y: 8 + (1 - y) * (height - 16))
    }

    private var plot: some View {
        let dots = curve.dots.map { place($0.x, $0.y) }
        return ZStack(alignment: .topLeading) {
            if let first = dots.first, let last = dots.last, width > 0 {
                Path { path in
                    path.addLines(dots)
                    path.addLine(to: CGPoint(x: last.x, y: height))
                    path.addLine(to: CGPoint(x: first.x, y: height))
                }
                .fill(ink.opacity(0.12))
                if let zero = curve.zero { dash(zero, Theme.axis) }
                if let level = curve.level { dash(level, Theme.warn) }
                Path { $0.addLines(dots) }
                    .stroke(ink, style: StrokeStyle(lineWidth: 2, lineJoin: .round))
                ForEach(curve.marks.indices, id: \.self) { index in deal(curve.marks[index], dots) }
                if let at, dots.indices.contains(at) {
                    Theme.textDim.frame(width: 1, height: height).offset(x: dots[at].x - 0.5)
                    dot(Theme.text, 11).position(dots[at])
                }
            }
        }
        .frame(maxWidth: .infinity, minHeight: height, maxHeight: height, alignment: .topLeading)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .overlay(alignment: .bottom) { Theme.axis.frame(height: 1) }
        .contentShape(Rectangle())
        .gesture(Scrub { x in
            at = x.map { Scrub.index(at: $0, width: width, count: curve.dots.count) }
        })
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: curve.spoken))
        .accessibilityValue(Text(verbatim: spoken))
        .accessibilityAdjustableAction(step)
    }

    private func dash(_ y: Double, _ color: Color) -> some View {
        Path { path in
            path.move(to: place(0, y))
            path.addLine(to: place(1, y))
        }
        .stroke(color, style: StrokeStyle(lineWidth: 1, dash: [5, 4]))
    }

    private func deal(_ mark: CurveMark, _ dots: [CGPoint]) -> some View {
        let at = Int(mark.at)
        let x = dots.indices.contains(at) ? dots[at].x : 0
        // Купив і продав того самого дня: одна крапка сховала б другу.
        let twin = !mark.buy && curve.marks.contains { $0.at == mark.at && $0.buy }
        return dot(mark.buy ? Theme.success : Theme.danger, 9)
            .position(x: x, y: place(0, mark.y).y - (twin ? 8 : 0))
    }

    private func dot(_ color: Color, _ size: CGFloat) -> some View {
        Circle().fill(color).overlay(Circle().stroke(Theme.surface, lineWidth: 2)).frame(width: size, height: size)
    }

    @ViewBuilder private var legend: some View {
        let kinds = [(true, "купівля", Theme.success), (false, "продаж", Theme.danger)]
            .filter { kind in curve.marks.contains { $0.buy == kind.0 } }
        if !kinds.isEmpty || curve.range != nil {
            Flow(across: 14, down: 2) {
                ForEach(kinds, id: \.1) { _, name, color in
                    HStack(spacing: 6) {
                        CatDot(color)
                        Text(verbatim: name)
                    }
                }
                if let range = curve.range { PhraseText(range) }
            }
            .font(.caption)
            .foregroundStyle(Theme.textMute)
            .padding(.top, 8)
        }
    }

    // MARK: - Голос

    private var spoken: String {
        point(at ?? curve.dots.count - 1)?.spoken(hidden: hidden) ?? ""
    }

    private func step(_ way: AccessibilityAdjustmentDirection) {
        at = Self.step(from: at, last: curve.dots.count - 1, forward: way == .increment)
    }

    /// Десята частина за крок: по одному дню довелося б махати сотні разів.
    static func step(from at: Int?, last: Int, forward: Bool) -> Int {
        let jump = max(1, last / 10)
        let here = at ?? last
        return min(last, max(0, forward ? here + jump : here - jump))
    }
}

extension CurvePoint {
    func spoken(hidden: Bool) -> String {
        let amount = sum.covered(hidden) ? hiddenSpoken() : sum.spoken
        let note = (hidden ? note?.hidden : note?.text).map { ", " + $0 } ?? ""
        return "\(title), \(amount)\(note)"
    }
}
