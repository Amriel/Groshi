import SwiftUI

struct LockScreen: View {
    let model: AppModel

    var body: some View {
        FullScreen {
            FaceMark()
                .stroke(Theme.text, style: StrokeStyle(lineWidth: 2.6, lineCap: .round, lineJoin: .round))
                .frame(width: 84, height: 84)
                .accessibilityHidden(true)
            FullTitle(title: "Гроші заблоковано",
                      text: "Дані на телефоні зашифровані, поки ви не підтвердите, що це ви.")
            NoteText(text: model.note)
        } bottom: {
            if model.busy {
                ProgressView().frame(minHeight: 50)
            } else {
                Button { Task { await model.unlock() } } label: { Text(verbatim: "Відкрити з Face ID") }
                    .buttonStyle(Main())
            }
            if model.canStartOver {
                Button {
                    model.presentWipe { model.closeSheet() }
                } label: { Text(verbatim: "Стерти дані й підключити знову") }
                    .buttonStyle(Danger())
            }
        }
    }
}

/// Значок Face ID із прототипу (поле 48×48).
private struct FaceMark: Shape {
    func path(in rect: CGRect) -> Path {
        let k = rect.width / 48
        func p(_ x: CGFloat, _ y: CGFloat) -> CGPoint { CGPoint(x: x * k, y: y * k) }
        var path = Path()
        // Чотири кути рамки.
        let corners: [(CGPoint, CGPoint, CGPoint)] = [
            (p(4, 14), p(4, 4), p(14, 4)), (p(34, 4), p(44, 4), p(44, 14)),
            (p(44, 34), p(44, 44), p(34, 44)), (p(14, 44), p(4, 44), p(4, 34)),
        ]
        for (from, corner, to) in corners {
            path.move(to: from)
            path.addArc(tangent1End: corner, tangent2End: to, radius: 5 * k)
            path.addLine(to: to)
        }
        for x in [16.0, 32.0] {
            path.move(to: p(x, 17))
            path.addLine(to: p(x, 21))
        }
        path.move(to: p(24, 17))
        path.addLine(to: p(24, 26))
        path.addLine(to: p(21.5, 26))
        path.move(to: p(17, 32))
        path.addCurve(to: p(31, 32), control1: p(21, 35.6), control2: p(27, 35.6))
        return path
    }
}
