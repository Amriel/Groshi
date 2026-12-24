import SwiftUI

extension AppModel {
    func presentScanner() {
        present("scan", height: 460) { [unowned self] in
            ScanView(close: { self.closeSheet() }) { code in Task { await self.scanned(code) } }
        }
    }
}

struct PairScreen: View {
    let model: AppModel
    #if targetEnvironment(simulator)
    /// У симуляторі камери немає.
    @State private var pasted = ""
    @Environment(\.rehearsal) private var rehearsal
    #endif

    /// Шість цифр трійками: так їх легше переносити на Mac.
    static func grouped(_ code: String) -> String {
        guard code.count == 6, code.allSatisfy(\.isNumber) else { return code }
        return code.prefix(3) + " " + code.suffix(3)
    }

    var body: some View {
        switch model.stage {
        case .pairing(let code): pairing(code)
        case .confirm: confirm
        default: start
        }
    }

    private func pairing(_ code: String?) -> some View {
        FullScreen {
            if let code {
                FullTitle(title: "Введіть ці цифри на Mac")
                Text(verbatim: Self.grouped(code))
                    .font(.system(.largeTitle, design: .monospaced, weight: .bold))
                    .foregroundStyle(Theme.text)
                    .lineLimit(1)
                    .minimumScaleFactor(0.5)
                    .accessibilityLabel(Text(verbatim: code.map(String.init).joined(separator: " ")))
            } else {
                ProgressView()
                FullTitle(title: "Зʼєднуємося з Mac…")
            }
        } bottom: {
            EmptyView()
        }
    }

    private var confirm: some View {
        FullScreen {
            FullTitle(title: "Mac написав „Підключено“?")
        } bottom: {
            Button { Task { await model.confirmed(true) } } label: { Text(verbatim: "Так") }
                .buttonStyle(Main())
            Button { Task { await model.confirmed(false) } } label: { Text(verbatim: "Ні") }
                .buttonStyle(Quiet())
        }
    }

    private var start: some View {
        FullScreen {
            Finder()
            FullTitle(title: "Підключіть до Mac")
            NoteText(text: model.note)
        } bottom: {
            steps.padding(.bottom, 4)
            Button { model.presentScanner() } label: { Text(verbatim: "Сканувати код") }
                .buttonStyle(Main())
            #if targetEnvironment(simulator)
            if rehearsal.pasteField {
                TextField("Рядок із QR", text: $pasted)
                    .textFieldStyle(.roundedBorder)
                    .autocorrectionDisabled()
                    .textInputAutocapitalization(.never)
                Button {
                    let line = pasted
                    pasted = ""
                    Task { await model.scanned(line) }
                } label: { Text(verbatim: "Підключити рядком") }
                    .buttonStyle(Quiet())
            }
            #endif
        }
    }

    private var steps: some View {
        func strong(_ text: String) -> Text { Text(verbatim: text).bold().foregroundStyle(Theme.text) }
        let lines = [
            Text("На Mac відкрийте \(strong("Налаштування, Телефон"))."),
            Text("Натисніть \(strong("Показати код")). Він діє 2 хвилини й лише раз."),
            Text("Наведіть камеру, а потім введіть на Mac \(strong("6 цифр")) з телефона."),
        ]
        return VStack(alignment: .leading, spacing: 12) {
            ForEach(lines.indices, id: \.self) { index in
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text(verbatim: "\(index + 1).").monospacedDigit()
                    lines[index].fixedSize(horizontal: false, vertical: true)
                }
                .accessibilityElement(children: .combine)
            }
        }
        .font(.subheadline)
        .foregroundStyle(Theme.textDim)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// Видошукач із прототипу: малюнок коду вигаданий, нічого не кодує.
private struct Finder: View {
    var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 26).fill(Theme.surface2)
            Canvas { context, _ in
                for index in 0..<169 where Self.filled(index / 13, index % 13) {
                    let cell = CGRect(x: (index % 13) * 9, y: (index / 13) * 9, width: 9, height: 9)
                    context.fill(Path(cell), with: .color(Theme.text))
                }
            }
            .frame(width: 117, height: 117)
            Brackets().stroke(Theme.accentInk, style: StrokeStyle(lineWidth: 4, lineCap: .round))
        }
        .frame(width: 220, height: 220)
        .accessibilityHidden(true)
    }

    private static func filled(_ r: Int, _ c: Int) -> Bool {
        func eye(_ a: Int, _ b: Int) -> Bool {
            r >= a && r < a + 5 && c >= b && c < b + 5
                && (r == a || r == a + 4 || c == b || c == b + 4 || (r == a + 2 && c == b + 2))
        }
        let corner = (r < 6 && c < 6) || (r < 6 && c > 6) || (r > 6 && c < 6)
        return eye(0, 0) || eye(0, 8) || eye(8, 0) || (!corner && (r * 7 + c * 5 + r * c) % 3 == 0)
    }
}

private struct Brackets: Shape {
    func path(in rect: CGRect) -> Path {
        var path = Path()
        let near: CGFloat = 14, far = rect.width - 14
        let corners: [(CGPoint, CGPoint, CGPoint)] = [
            (CGPoint(x: near, y: 50), CGPoint(x: near, y: near), CGPoint(x: 50, y: near)),
            (CGPoint(x: far - 36, y: near), CGPoint(x: far, y: near), CGPoint(x: far, y: 50)),
            (CGPoint(x: far, y: far - 36), CGPoint(x: far, y: far), CGPoint(x: far - 36, y: far)),
            (CGPoint(x: 50, y: far), CGPoint(x: near, y: far), CGPoint(x: near, y: far - 36)),
        ]
        for (from, corner, to) in corners {
            path.move(to: from)
            path.addArc(tangent1End: corner, tangent2End: to, radius: 20)
            path.addLine(to: to)
        }
        return path
    }
}
