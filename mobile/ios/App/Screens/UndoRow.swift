import SwiftUI

/// «Скасувати останню зміну» внизу списку.
struct UndoRow: View {
    let model: AppModel
    let ledger: Ledger
    let desk: Desk
    /// Чи питали Mac саме звідси: відповідь стоїть там, де натиснули.
    let asked: Bool
    /// На «Підписках» і в «Боргах» чужу зміну не пропонуємо: рахунок там скасували б наосліп.
    var place: UndoPlace?
    let ask: () -> Void

    var body: some View {
        let answer = asked ? desk.notice : nil
        let undo = desk.undo(ledger).flatMap { place == nil || $0.place == place ? $0 : nil }
        let why = desk.action == nil ? undo?.blocked : nil
        let off = desk.action != nil || undo == nil || why != nil
        let flying = desk.action == .undo && (asked || place == nil)
        // І поки летить: блок у самому низу, без нього список підстрибнув би на його висоту.
        if undo != nil || answer != nil || flying {
            VStack(spacing: 8) {
                Button {
                    guard let undo else { return }
                    model.ask("Скасувати останню зміну?", "\(undo.title). \(undo.text)",
                              yes: "Скасувати зміну", no: "Лишити як є")
                    {
                        ask()
                        Task { await desk.send(.undo) { try $0.prepareUndo(ledger: ledger) } }
                    }
                } label: {
                    Text(verbatim: flying && answer == nil ? "Скасовую…" : "Скасувати останню зміну")
                }
                .buttonStyle(Quiet())
                .disabled(off)
                .opacity(undo == nil || why != nil ? 0.4 : 1)
                // Під кнопкою — що саме скасується: «остання» людина памʼятає не завжди.
                NoticeLine(text: answer?.text, good: answer?.good ?? false,
                           rest: (why ?? undo?.title).map { Phrase(text: $0, hidden: $0) })
            }
            .padding(.top, 26)
        }
    }
}
