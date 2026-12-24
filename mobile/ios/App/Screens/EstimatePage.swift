import SwiftUI

/// Кошторис проєкту: ціна вгорі, роботи й умови, збереження на Mac.
struct EstimatePage: View {
    let model: AppModel
    let ledger: Ledger
    let key: String
    /// Курсор у полі клієнта: під ним видно наявних.
    @State private var naming = false
    @Environment(\.hideSums) private var hidden

    var body: some View {
        if let desk = model.desk, let view = desk.estimate(ledger, key, now: model.now) {
            PageFrame(title: view.name.text.isEmpty ? "Новий кошторис" : view.name.text,
                      sub: [view.client.text, view.paidNote ?? view.stateLabel].filter { !$0.isEmpty }
                          .joined(separator: " · "),
                      back: model.closePage,
                      more: view.editable ? { model.presentEstimateMenu(ledger, view) } : nil)
            {
                price(view)
            } middle: {
                if let conflict = view.conflict { self.conflict(desk, conflict) }
                works(desk, view)
                terms(desk, view)
            } foot: {
                foot(desk, view)
            }
        } else {
            PageFrame(title: "Кошторис", back: model.closePage) {
                EmptyView()
            } middle: {
                NothingCard(text: model.desk == nil ? "Чернетки не відкрилися: вийдіть до списку"
                    : "Цього кошторису в останніх даних немає")
            } foot: {
                Button(action: model.closePage) { Text(verbatim: "До списку") }.buttonStyle(Quiet())
            }
        }
    }

    // MARK: - Ціна

    private func price(_ view: EstimateView) -> some View {
        Card(padding: 14) {
            SumText(view.totals.taxed)
                .font(.title.weight(.bold))
                .foregroundStyle(Theme.text)
            SumsLine(sums: view.totals)
        }
    }

    // MARK: - Роботи

    private func works(_ desk: Desk, _ view: EstimateView) -> some View {
        Block(title: "Роботи") {
            if view.rows.isEmpty {
                NothingCard(text: "Рядків ще немає")
            } else {
                Card {
                    Divided(view.rows) { row in
                        Button { model.presentRow(key: key, row: row.row) } label: { line(row) }
                            .buttonStyle(RowPress())
                    }
                }
            }
            if view.canAddRow {
                Button { add(desk) } label: { Text(verbatim: "Додати рядок") }
                    .buttonStyle(Quiet())
                    .disabled(desk.settling(key))
            }
        }
        .padding(.top, -18)
    }

    private func line(_ row: EstimateRow) -> some View {
        let bad = [row.task, row.days, row.rate, row.ot, row.ind, row.note].compactMap(\.error).first
        return RowLine(title: row.task.text.isEmpty ? "Без назви" : row.task.text,
                       sub: bad ?? (hidden ? row.summary.hidden : row.summary.text), lines: 2,
                       subInk: bad == nil ? Theme.textMute : Theme.danger)
        {
            CatDot(slot: row.kind.slot)
        } tail: {
            SumText(row.sums.taxed)
        }
    }

    private func add(_ desk: Desk) {
        guard let made = desk.edit(key, { try $0.addRow(ledger: ledger, key: key, now: model.now) }),
              let row = made.rows.last
        else { return }
        model.presentRow(key: key, row: row.row, new: true)
    }

    // MARK: - Умови

    private func terms(_ desk: Desk, _ view: EstimateView) -> some View {
        let set = { (field: EstimateField, text: String) in
            _ = desk.edit(key) {
                try $0.setField(ledger: ledger, key: key, field: field, text: text, now: model.now)
            }
        }
        return Block(title: "Умови") {
            Card {
                FieldLine(label: "Клієнт", field: view.client, focus: { naming = $0 }) { set(.client, $0) }
                if naming {
                    ClientChips(clients: desk.projects(ledger, .all).clients, typed: view.client.text) { set(.client, $0) }
                        .padding(.leading, 16)
                        .padding(.bottom, 10)
                }
                Rule()
                FieldLine(label: "Назва", field: view.name) { set(.name, $0) }
                Rule()
                FieldLine(label: "Ставка за день", field: view.rate, kind: .money, unit: "$") { set(.rate, $0) }
                Rule()
                FieldLine(label: "Податок", field: view.tax, kind: .number, unit: "%") { set(.tax, $0) }
                Rule()
                FieldLine(label: "Курс", field: view.usd, kind: .number, unit: "₴ за 1 $") { set(.usd, $0) }
            }
            .disabled(desk.settling(key))
        }
    }

    // MARK: - Конфлікт

    private func conflict(_ desk: Desk, _ conflict: Conflict) -> some View {
        Card(padding: 16) {
            VStack(alignment: .leading, spacing: 12) {
                Text(verbatim: conflict.message)
                    .font(.headline)
                    .foregroundStyle(Theme.text)
                    .fixedSize(horizontal: false, vertical: true)
                Columns {
                    side("На телефоні", conflict.mine)
                    if let mac = conflict.mac { side("На Mac", mac) }
                }
                if conflict.canKeep {
                    Button {
                        desk.edit(key) { try $0.keepMine(ledger: ledger, key: key, now: model.now) }
                    } label: { Text(verbatim: "Лишити з телефона") }
                        .buttonStyle(Quiet())
                }
                Button {
                    model.ask("Взяти кошторис із Mac?", "Набране на телефоні зникне.", yes: "Взяти з Mac",
                              no: "Не брати", danger: true) { discard(desk) }
                } label: { Text(verbatim: conflict.mac == nil ? "Відкинути з телефона" : "Взяти з Mac") }
                    .buttonStyle(Quiet())
            }
        }
        .padding(.bottom, 26)
    }

    private func side(_ title: String, _ sums: EstimateSums) -> some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(verbatim: title).font(.footnote).foregroundStyle(Theme.textMute)
            SumText(sums.taxed).font(.title3.weight(.bold)).foregroundStyle(Theme.text)
            Text(verbatim: sums.days).font(.footnote).foregroundStyle(Theme.textMute)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
    }

    private func discard(_ desk: Desk) {
        desk.edit(key) { $0.discard(key: key) }
        // Нового проєкту на Mac немає: показувати вже нічого.
        if desk.estimate(ledger, key, now: model.now) == nil { model.closePage() }
    }

    // MARK: - Низ

    @ViewBuilder private func foot(_ desk: Desk, _ view: EstimateView) -> some View {
        VStack(spacing: 6) {
            // За конфлікту дані вже свіжі: відмова з порадою оновити їх лише збила б.
            let notice = view.conflict == nil ? desk.notice : nil
            NoticeLine(text: notice?.text, good: notice?.good ?? false, rest: state(desk, view))
            if view.editable {
                let next = step(desk, view)
                Button(action: next.act) { Text(verbatim: next.title) }
                    .buttonStyle(Main())
                    .disabled(!next.on)
                    .opacity(next.on ? 1 : 0.4)
            }
        }
    }

    /// Стара ціна поряд із новою — просто над «Зберегти»: окреме перепитування лише навчило
    /// б тиснути не читаючи.
    private func state(_ desk: Desk, _ view: EstimateView) -> Phrase {
        let plain = { (text: String) in Phrase(text: text, hidden: text) }
        if let why = view.lockedNote { return plain(why) }
        if desk.action == .status { return plain("Передаю на Mac…") }
        if desk.settling(key) { return plain("Збережено на Mac") }
        if view.conflict != nil { return plain("Виберіть угорі, який кошторис лишити") }
        if view.unknown { return plain("Mac не підтвердив збереження. Перевірка не збереже його двічі") }
        if let error = view.error { return plain(error) }
        if view.isNew { return plain("На Mac його ще немає") }
        guard view.changed, let mac = view.mac?.taxed else { return plain("Усе збережено на Mac") }
        return Phrase(text: "На Mac зараз \(mac.text)", hidden: "На Mac зараз \(mac.hidden)")
    }

    private func step(_ desk: Desk, _ view: EstimateView) -> (title: String, on: Bool, act: () -> Void) {
        let save = { () in _ = Task { await desk.save(ledger, key, now: model.now) } }
        if desk.settling(key) {
            // Збережено, а свіжі дані не прийшли: до них правити нічого.
            let waiting = desk.action != nil || model.busy
            return (waiting ? "Оновлюю…" : "Оновити дані", !waiting, { Task { await model.refresh() } })
        }
        if desk.action == .save(key) { return ("Зберігаю…", false, save) }
        if view.unknown { return ("Перевірити на Mac", desk.action == nil, save) }
        if view.changed || view.isNew { return ("Зберегти на Mac", view.canSave && desk.action == nil, save) }
        return ("Скласти рахунок", desk.action == nil, { model.open(.invoice(key)) })
    }
}

/// «без податку 1 250 $ · 54 340 ₴ · 4 дні» одним рядком: перенесений штовхав би все під собою.
private struct SumsLine: View {
    let sums: EstimateSums
    @Environment(\.hideSums) private var hidden

    var body: some View {
        let show = { (sum: Sum) in hidden ? sum.hidden : sum.text }
        let say = { (sum: Sum) in hidden ? hiddenSpoken() : sum.spoken }
        let parts = { (word: (Sum) -> String) in
            (["без податку " + word(sums.net)] + (sums.uah.map { [word($0)] } ?? []) + [sums.days])
                .joined(separator: " · ")
        }
        Text(verbatim: parts(show))
            .font(.footnote)
            .monospacedDigit()
            .foregroundStyle(Theme.textMute)
            .lineLimit(1)
            .minimumScaleFactor(0.6)
            .accessibilityLabel(Text(verbatim: parts(say)))
    }
}
