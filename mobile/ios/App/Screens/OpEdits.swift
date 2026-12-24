import SwiftUI

/// Що можна змінити в операції: категорія, примітка, мітка, борг, повернення; додану вручну — ще й
/// видалити. Є лише тоді, коли дозволив Mac і телефон бачить операцію цілою.
struct OpEdits: View {
    let model: AppModel
    let ledger: Ledger
    let edit: OpEdit
    let title: String
    let cat: String
    let slot: UInt8
    /// Знову відкрити картку, з якої пішли у форму чи вибір.
    let back: @MainActor () -> Void

    var body: some View {
        if let desk = model.desk {
            VStack(spacing: 10) {
                Card(fill: Theme.surface2) {
                    MoveLine(title: cat.isEmpty ? "Без категорії" : cat, value: "Змінити", slot: slot) {
                        model.presentEntry(.opCategory(op: edit.id), back: back)
                    }
                    Rule()
                    MoveLine(title: edit.note) { model.presentEntry(.opNote(op: edit.id), back: back) }
                    if let refund = edit.refund {
                        Rule()
                        if refund {
                            ActionLine(title: "Це не повернення") { setRefund(desk, false) }
                        } else {
                            MoveLine(title: "Це повернення грошей") { model.presentRefund(edit.id, back: back) }
                        }
                    }
                    if !edit.tags.isEmpty {
                        Rule()
                        tags(desk)
                    }
                    if let debt = edit.debt {
                        Rule()
                        MoveLine(title: "Хто винен", value: debt.who) {
                            model.presentEntry(.opDebt(op: edit.id), back: back)
                        }
                        Rule()
                        ActionLine(title: "Повернули", on: debt.back) { setBack(desk, debt) }
                    }
                    if let after = edit.delete {
                        Rule()
                        ActionLine(title: desk.action == .delete(edit.id) ? "Видаляю…" : "Видалити операцію",
                                   danger: true) { remove(after) }
                    }
                }
                .disabled(desk.action != nil)
                AnswerRow(desk: desk, undo: canUndo(desk), idle: "Подробиці") { model.takeBack(desk) }
            }
        }
    }

    private func tags(_ desk: Desk) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(verbatim: "Мітка").font(.footnote).foregroundStyle(Theme.textMute)
            Flow(across: 6, down: 6) {
                ForEach(edit.tags, id: \.kind) { tag in
                    FilterChip(title: tag.name, on: tag.on) { pick(desk, tag) }
                }
            }
            .dynamicTypeSize(...DynamicTypeSize.accessibility2)
        }
        .padding(EdgeInsets(top: 11, leading: 16, bottom: 14, trailing: 16))
    }

    /// Скасовується остання зміна, тож лише там, де її щойно зробили.
    private func canUndo(_ desk: Desk) -> Bool {
        guard desk.action == nil, desk.notice?.good == true, desk.last?.op == edit.id,
              let undo = desk.undo(ledger)
        else { return false }
        return undo.place == .operations && undo.blocked == nil
    }

    private func pick(_ desk: Desk, _ tag: TagChoice) {
        // Борг без імені на Mac теж буває, та ім'я тут і є тим, заради чого його ставлять.
        if tag.kind == .debt, !tag.on { return model.presentEntry(.opDebt(op: edit.id), back: back) }
        let ledger = ledger, id = edit.id
        Task { await desk.send(.tag(id)) { try $0.prepareTag(ledger: ledger, op: id, tag: tag.on ? nil : tag.kind) } }
    }

    private func setRefund(_ desk: Desk, _ on: Bool) {
        let ledger = ledger, id = edit.id
        Task { await desk.send(.refund(id)) { try $0.prepareRefund(ledger: ledger, op: id, refund: on, of: nil) } }
    }

    private func remove(_ after: String) {
        let model = model, id = edit.id, back = back
        model.ask("Видалити «\(title)»?", after, yes: "Видалити", no: "Лишити", danger: true, back: back) {
            back()
            Task { await model.deleteOp(id) }
        }
    }

    private func setBack(_ desk: Desk, _ debt: OpDebtView) {
        let ledger = ledger
        Task {
            await desk.send(.returned(debt.key)) {
                try $0.prepareDebtBack(ledger: ledger, key: debt.key, back: !debt.back)
            }
        }
    }
}

/// Рядок, що веде далі: у форму чи до вибору.
struct MoveLine: View {
    let title: String
    var value = ""
    /// Крапка категорії перед назвою.
    var slot: UInt8?
    let open: () -> Void
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        Button(action: open) {
            HStack(spacing: 8) {
                if let slot { CatDot(slot: slot) }
                // На великому шрифті поряд коротка «Кафе» рвалася б посеред слова.
                TitleAmount(stacked: size.isAccessibilitySize) {
                    Text(verbatim: title).font(.subheadline.weight(.medium)).foregroundStyle(Theme.text)
                    if !value.isEmpty {
                        Text(verbatim: value).font(.subheadline).foregroundStyle(Theme.textMute)
                            .lineLimit(1).minimumScaleFactor(0.7)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                Arrow(open: false)
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity, minHeight: 50, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .accessibilityElement(children: .combine)
    }
}

extension AppModel {
    /// Відмова стоїть у картці, з якої видаляли. Після «готово» картки вже нема на що дивитися, тож
    /// на її місці — що видалено й «Скасувати».
    func deleteOp(_ id: String) async {
        guard let desk, let ledger else { return }
        let card = sheet?.id
        let sent = await desk.send(.delete(id)) { try $0.prepareDelete(ledger: ledger, op: id) }
        // Картку вже закрили: шторка з нізвідки лякала б.
        guard let sent, sent.kind == .done, let card, sheet?.id == card else { return }
        presentDone(sent.message)
    }

    /// За яку покупку повернули гроші: її категорія перейде й на повернення.
    func presentRefund(_ op: String, back: @escaping @MainActor () -> Void) {
        desk?.dismissNotice()
        present("refund") { [unowned self] in RefundSheet(model: self, op: op, back: back) }
    }
}

private struct RefundSheet: View {
    let model: AppModel
    let op: String
    let back: @MainActor () -> Void
    @State private var seen = false

    var body: some View {
        let picks = model.ledger?.refundPicks(op: op, now: model.now) ?? []
        VStack(alignment: .leading, spacing: 0) {
            SheetTitle(title: "За що повернули?", sub: picks.isEmpty
                ? "Схожої покупки за останні пів року немає. Гроші можна позначити поверненням і без неї."
                : "Повернення зменшить витрати категорії, а не стане доходом.")
            Card(fill: Theme.surface2) {
                ForEach(picks, id: \.op) { pick in
                    Button { send(pick.op) } label: {
                        RowLine(title: pick.title, sub: pick.sub, lines: 2) {} tail: { SumText(pick.sum) }
                    }
                    .buttonStyle(RowPress())
                    Rule()
                }
                ActionLine(title: picks.isEmpty ? "Позначити поверненням" : "Іншої покупки в списку немає",
                           sub: picks.isEmpty ? nil : "Позначити поверненням без неї") { send(nil) }
            }
            .disabled(!seen || model.desk?.action != nil)
            .padding(.bottom, 14)
            Button(action: back) { Text(verbatim: "Назад") }
                .buttonStyle(Quiet())
                .dynamicTypeSize(...DynamicTypeSize.accessibility2)
        }
        // Шторка виростає під пальцем: друге торкання поспіль вибрало б покупку наосліп.
        .task {
            try? await Task.sleep(for: .milliseconds(600))
            seen = true
        }
    }

    private func send(_ purchase: String?) {
        guard let desk = model.desk, let ledger = model.ledger else { return }
        // Відповідь стоятиме в картці, разом зі «Скасувати».
        back()
        Task {
            await desk.send(.refund(op)) { try $0.prepareRefund(ledger: ledger, op: op, refund: true, of: purchase) }
        }
    }
}
