import SwiftUI

extension AppModel {
    func presentNewEstimate(_ ledger: Ledger) {
        presentForm("newEstimate") { [unowned self] in
            NewEstimate(model: self, ledger: ledger)
        } foot: { [unowned self] in
            Button { self.closeSheet() } label: { Text(verbatim: "Назад") }.buttonStyle(Quiet())
        }
    }
}

/// Клієнт і з чого почати. Кошторис відкривається одразу, на Mac він піде зі збереженням.
private struct NewEstimate: View {
    let model: AppModel
    let ledger: Ledger
    @State private var client = ""
    @State private var copying = false

    var body: some View {
        if let desk = model.desk {
            let list = desk.projects(ledger, .all)
            VStack(alignment: .leading, spacing: 0) {
                SheetTitle(title: "Новий кошторис")
                Card(fill: Theme.surface2) {
                    FieldLine(label: "Клієнт", field: FieldView(text: client, locked: false, error: nil)) { client = $0 }
                }
                ClientChips(clients: list.clients, typed: client) { client = $0 }
                    .padding(.vertical, 10)
                Card(fill: Theme.surface2) {
                    if copying {
                        let rows = list.groups.flatMap(\.rows).filter { !$0.unsaved }
                        ActionLine(title: "Інший початок", sub: "Порожній або за шаблоном") { copying = false }
                        ForEach(rows, id: \.key) { row in
                            Rule()
                            ActionLine(title: row.name, sub: "\(row.client) · \(row.days)") { copy(desk, row) }
                        }
                    } else {
                        ActionLine(title: "Порожній кошторис", sub: "Ставка, податок і курс — з останнього проєкту") {
                            make(desk) { try $0.newEstimate(ledger: ledger, client: client, now: model.now) }
                        }
                        ForEach(list.templates, id: \.index) { template in
                            Rule()
                            ActionLine(title: template.name, sub: "Шаблон · \(template.rows)") {
                                make(desk) {
                                    try $0.newFromTemplate(ledger: ledger, template: template.index, client: client,
                                                           now: model.now)
                                }
                            }
                        }
                        Rule()
                        ActionLine(title: "Копія проєкту", sub: "Ті самі роботи й ціни") { copying = true }
                    }
                }
                if let notice = desk.notice {
                    NoticeLine(text: notice.text, good: notice.good).padding(.top, 8)
                }
            }
        }
    }

    private func make(_ desk: Desk, _ work: (Drafts) throws -> EstimateView) {
        guard let made = desk.edit(nil, work) else { return }
        model.closeSheet()
        model.open(.estimate(made.key))
    }

    private func copy(_ desk: Desk, _ row: ProjectRow) {
        make(desk) { drafts in
            let made = try drafts.copyEstimate(ledger: ledger, key: row.key, now: model.now)
            guard !client.isEmpty else { return made }
            return try drafts.setField(ledger: ledger, key: made.key, field: .client, text: client, now: model.now)
        }
    }
}

/// Наявні клієнти під полем: дотик підставляє назву. Ряд стоїть і порожній, інакше
/// вміст під ним стрибав би з кожною літерою.
struct ClientChips: View {
    let clients: [String]
    let typed: String
    let pick: (String) -> Void

    var body: some View {
        let query = typed.trimmingCharacters(in: .whitespaces)
        let fit = clients.filter { query.isEmpty || ($0 != query && $0.localizedCaseInsensitiveContains(query)) }
        ScrollView(.horizontal) {
            HStack(spacing: 6) {
                ForEach(fit, id: \.self) { name in
                    FilterChip(title: name, on: false) { pick(name) }
                }
                Color.clear.frame(width: 0)
            }
            .frame(minHeight: 46)
        }
        .scrollIndicators(.hidden)
        .scrollClipDisabled()
    }
}
