import SwiftUI

extension AppModel {
    /// «···» на сторінці кошторису.
    func presentEstimateMenu(_ ledger: Ledger, _ view: EstimateView) {
        present("estimateMenu") { [unowned self] in EstimateMenu(model: self, ledger: ledger, view: view) }
    }
}

private struct EstimateMenu: View {
    let model: AppModel
    let ledger: Ledger
    let view: EstimateView

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            SheetTitle(title: view.name.text.isEmpty ? "Новий кошторис" : view.name.text, sub: view.paidNote)
                .padding(.bottom, -14)
            if !view.isNew {
                Card(fill: Theme.surface2) {
                    ActionLine(title: "В роботі", on: view.state == .active) { put(.active) }
                    Rule()
                    ActionLine(title: "Чекає оплати", on: view.state == .done) { put(.done) }
                    Rule()
                    ActionLine(title: "Оплачено сьогодні", on: view.state == .paid) { put(.paid) }
                    Rule()
                    ActionLine(title: "Оплачено іншого дня") {
                        model.presentDay("Коли оплатили?", ledger: ledger, iso: nil,
                                         back: { model.presentEstimateMenu(ledger, view) }) { put(.paid, $0) }
                    }
                }
            }
            Card(fill: Theme.surface2) {
                if !view.isNew {
                    ActionLine(title: "Зробити копію", sub: "Новий кошторис із тими самими роботами") { copy() }
                }
                if view.changed || view.isNew || view.unknown {
                    if !view.isNew { Rule() }
                    ActionLine(title: view.isNew ? "Видалити чернетку" : "Відкинути зміни", danger: true) { drop() }
                }
            }
            Button { model.closeSheet() } label: { Text(verbatim: "Готово") }.buttonStyle(Quiet())
        }
    }

    private func put(_ to: ProjectState, _ date: String? = nil) {
        model.closeSheet()
        guard let desk = model.desk, to != view.state || date != nil else { return }
        let (ledger, key, now) = (ledger, view.key, model.now)
        Task { await desk.send(.status) { try $0.prepareStatus(ledger: ledger, key: key, to: to, date: date, now: now) } }
    }

    private func copy() {
        let made = model.desk?.edit { try $0.copyEstimate(ledger: ledger, key: view.key, now: model.now) }
        model.closeSheet()
        if let made { model.open(.estimate(made.key)) }
    }

    private func drop() {
        let text = view.isNew ? "На Mac цього кошторису немає, тож він зникне зовсім."
            : view.unknown ? "Повернеться те, що на Mac. Якщо збереження туди вже дійшло, воно там і лишиться."
            : "Повернеться те, що зараз на Mac."
        model.ask(view.isNew ? "Видалити чернетку?" : "Відкинути зміни?", text,
                  yes: view.isNew ? "Видалити" : "Відкинути", no: "Лишити", danger: true)
        {
            guard let desk = model.desk else { return }
            desk.edit(view.key) { $0.discard(key: view.key) }
            if view.isNew { model.closePage() }
        }
    }
}
