import SwiftUI

extension AppModel {
    /// Редактор рядка. Набране одразу в чернетці, тож «Скасувати» тут немає.
    func presentRow(key: String, row: UInt32, new: Bool = false) {
        presentForm("row\(row)") { [unowned self] in
            RowForm(model: self, key: key, id: row, new: new)
        } foot: { [unowned self] in
            Button { self.closeSheet() } label: { Text(verbatim: "Готово") }.buttonStyle(Main())
        }
    }
}

private struct RowForm: View {
    let model: AppModel
    let key: String
    let id: UInt32
    let new: Bool
    @State private var removing = false

    var body: some View {
        if let ledger = model.ledger, let desk = model.desk,
           let view = desk.estimate(ledger, key, now: model.now),
           let at = view.rows.firstIndex(where: { $0.row == id })
        {
            content(desk, ledger, view, at)
        }
    }

    private func content(_ desk: Desk, _ ledger: Ledger, _ view: EstimateView, _ at: Int) -> some View {
        let row = view.rows[at]
        let now = model.now
        let set = { (field: RowField, text: String) in
            _ = desk.edit(key) {
                try $0.setRowField(ledger: ledger, key: key, row: id, field: field, text: text, now: now)
            }
        }
        return VStack(alignment: .leading, spacing: 12) {
            VStack(alignment: .leading, spacing: 1) {
                SumText(row.sums.taxed).font(.title.weight(.bold)).foregroundStyle(Theme.text)
                PhraseText(row.summary)
                    .font(.footnote)
                    .foregroundStyle(Theme.textMute)
                    .lineLimit(2, reservesSpace: true)
            }
            Card(fill: Theme.surface2) {
                FieldLine(label: "Робота", field: row.task, start: new) { set(.task, $0) }
            }
            kinds(desk, ledger, view, row)
            Card(fill: Theme.surface2) {
                if view.editable {
                    Segments(items: [false, true], selected: row.units, title: { $0 ? "Одиниці" : "Дні" }) { units in
                        desk.edit(key) {
                            try $0.setRowUnits(ledger: ledger, key: key, row: id, units: units, now: now)
                        }
                    }
                    Rule()
                }
                FieldLine(label: row.units ? "Кількість" : "Днів", field: row.days, kind: .number) { set(.days, $0) }
                Rule()
                FieldLine(label: row.units ? "Ціна за одиницю" : "Ставка за день", field: row.rate, kind: .money,
                          unit: "$") { set(.rate, $0) }
                Rule()
                // У поштучній роботі овертайму немає, а місце лишається: решта не стрибає.
                FieldLine(label: "Овертайм, днів", field: row.units ? FieldView(text: "", locked: true, error: nil) : row.ot,
                          kind: .number) { set(.ot, $0) }
                    .opacity(row.units ? 0.4 : 1)
                Rule()
                FieldLine(label: "Окремі витрати", field: row.ind, kind: .money, unit: "$", signed: true) { set(.ind, $0) }
            }
            Card(fill: Theme.surface2) {
                FieldLine(label: "Нотатка", field: row.note) { set(.note, $0) }
            }
            if view.editable { order(desk, ledger, view, at) }
        }
    }

    @ViewBuilder private func kinds(_ desk: Desk, _ ledger: Ledger, _ view: EstimateView, _ row: EstimateRow) -> some View {
        if view.editable {
            ScrollViewReader { proxy in
                ScrollView(.horizontal) {
                    HStack(spacing: 6) {
                        ForEach(view.workTypes, id: \.key) { type in
                            FilterChip(title: type.name, on: type.key == row.kind.key, slot: type.slot) {
                                desk.edit(key) {
                                    try $0.setRowKind(ledger: ledger, key: key, row: id, kind: type.key, now: model.now)
                                }
                            }
                            .id(type.key)
                        }
                    }
                }
                .scrollIndicators(.hidden)
                .scrollClipDisabled()
                .onAppear { proxy.scrollTo(row.kind.key, anchor: .center) }
            }
        } else {
            HStack(spacing: 8) {
                CatDot(slot: row.kind.slot)
                Text(verbatim: row.kind.name).font(.subheadline.weight(.medium)).foregroundStyle(Theme.text)
            }
            .padding(.horizontal, 2)
        }
    }

    private func order(_ desk: Desk, _ ledger: Ledger, _ view: EstimateView, _ at: Int) -> some View {
        let move = { (to: Int) in
            _ = desk.edit(key) {
                try $0.moveRow(ledger: ledger, key: key, row: id, to: UInt32(to), now: model.now)
            }
        }
        return VStack(spacing: 10) {
            HStack(spacing: 10) {
                Button { move(at - 1) } label: { Text(verbatim: "Вище") }
                    .disabled(at == 0)
                    .opacity(at == 0 ? 0.4 : 1)
                Button { move(at + 1) } label: { Text(verbatim: "Нижче") }
                    .disabled(at == view.rows.count - 1)
                    .opacity(at == view.rows.count - 1 ? 0.4 : 1)
            }
            .buttonStyle(Quiet())
            // Перепитує на тому ж місці: друга шторка закрила б набране.
            Button {
                guard removing else { return removing = true }
                model.closeSheet()
                desk.edit(key) { try $0.removeRow(ledger: ledger, key: key, row: id, now: model.now) }
            } label: { Text(verbatim: removing ? "Точно прибрати?" : "Прибрати рядок") }
                .buttonStyle(Danger())
        }
    }
}
