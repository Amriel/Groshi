import SwiftUI

/// Підписки: скільки на місяць, активні, зупинені, знайдені, але не підтверджені, і вимкнені.
struct SubsList: View {
    let model: AppModel
    let ledger: Ledger
    let periods: Periods
    @Binding var tab: Tab
    @State private var undone = false
    @Environment(\.rehearsal) private var rehearsal

    var body: some View {
        let subs = ledger.regulars(now: model.now)
        FoldRoom { fold in
            if !subs.known {
                NothingCard(text: "Підписки зʼявляться, коли програма на Mac оновиться")
            } else {
                if subs.active.isEmpty && subs.stopped.isEmpty {
                    NothingCard(text: "Підтверджених підписок немає")
                    if subs.canAdd, model.desk != nil { add }
                } else {
                    SummaryCard(label: "На місяць", total: subs.month, alt: subs.monthAlt) {
                        SumText(subs.year, suffix: "на рік")
                        Text(verbatim: subs.count)
                    }
                    if subs.canAdd, model.desk != nil { add }
                    block("Активні", subs.active)
                    block("Зупинені", subs.stopped)
                }
                block("Схоже на підписки", subs.finds, note: subs.canAdd && model.desk != nil
                    ? "Відкрийте, щоб підтвердити чи відхилити" : "Підтвердити чи відхилити їх можна на Mac")
                if !subs.off.isEmpty {
                    Card {
                        Fold(title: "Вимкнені", count: subs.offCount, open: periods.offOpen) {
                            fold { periods.offOpen.toggle() }
                        } rows: {
                            ForEach(subs.off, id: \.key) { row in
                                Rule()
                                line(row, inset: true)
                            }
                        }
                    }
                    .padding(.top, 26)
                }
                if let desk = model.desk {
                    UndoRow(model: model, ledger: ledger, desk: desk, asked: undone, place: .subscriptions) { undone = true }
                }
            }
        }
        .task {
            // Лише знімки симулятора: `sub:<номер>` — за порядком на екрані.
            guard let text = rehearsal.sheet, text.hasPrefix("sub:"), let at = Int(text.dropFirst(4)) else { return }
            let rows = subs.active + subs.stopped + subs.finds + subs.off
            if rows.indices.contains(at) { open(rows[at]) }
        }
        .onAppear { if rehearsal.open == "off" { periods.offOpen = true } }
    }

    private var add: some View {
        Button { model.presentEntry(.newSubscription) } label: { Text(verbatim: "Нова підписка") }
            .buttonStyle(Quiet())
            .padding(.top, 12)
    }

    @ViewBuilder private func block(_ title: String, _ rows: [RegularRow], note: String? = nil) -> some View {
        if !rows.isEmpty {
            Block(title: title) {
                if let note {
                    Text(verbatim: note)
                        .font(.footnote)
                        .foregroundStyle(Theme.textMute)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.horizontal, 2)
                }
                Card {
                    Divided(rows) { line($0) }
                }
            }
        }
    }

    private func line(_ row: RegularRow, inset: Bool = false) -> some View {
        Button { open(row) } label: { RegularLine(row: row, inset: inset) }.buttonStyle(RowPress())
    }

    private func open(_ row: RegularRow) {
        model.desk?.dismissNotice()
        model.presentRegular(row.key, in: ledger, periods: periods, tab: $tab)
    }
}

private struct RegularLine: View {
    let row: RegularRow
    /// Під заголовком, що розгортається: назви стоять в один стовпчик із його назвою.
    var inset = false

    var body: some View {
        RowLine(title: row.title, sub: row.sub, lines: 2) {
            if inset { Color.clear.frame(width: 14, height: 1) }
            if !row.day.isEmpty { DateColumn(day: row.day, mon: row.mon) }
        } tail: {
            SideColumn {
                if let sum = row.sum {
                    SumText(sum)
                } else {
                    Text(verbatim: "сума невідома").foregroundStyle(Theme.textMute)
                }
            } note: {
                if let own = row.own { SumText(own) }
            }
        }
    }
}

extension AppModel {
    /// Лише відбиток: стан щоразу з найсвіжішого знімка, інакше після відновлення картка
    /// показувала б «вимкнена».
    func presentRegular(_ key: String, in ledger: Ledger, periods: Periods, tab: Binding<Tab>) {
        guard ledger.regularCard(now: now, key: key) != nil else { return }
        present("sub-\(key)") { [unowned self] in RegularSheet(model: self, key: key, periods: periods, tab: tab) }
    }
}

private struct RegularSheet: View {
    let model: AppModel
    let key: String
    let periods: Periods
    @Binding var tab: Tab
    /// Шторка виростає під пальцем, що щойно відкрив її в списку: друге торкання поспіль
    /// відновило б підписку, про яку ніхто не думав.
    @State private var seen = false

    var body: some View {
        let card = model.ledger?.regularCard(now: model.now, key: key)
        VStack(alignment: .leading, spacing: 0) {
            SheetTitle(title: card?.title ?? "Підписка", sub: card?.every)
            if let card {
                about(card)
                actions(card)
            } else {
                Text(verbatim: "Такої підписки вже немає")
                    .font(.subheadline)
                    .foregroundStyle(Theme.textMute)
                    .padding(.bottom, 14)
                Button { model.closeSheet() } label: { Text(verbatim: "Готово") }.buttonStyle(Quiet())
            }
        }
        .task {
            try? await Task.sleep(for: .milliseconds(600))
            seen = true
        }
    }

    @ViewBuilder private func about(_ card: RegularCard) -> some View {
        if let sum = card.sum {
            VStack(alignment: .leading, spacing: 2) {
                SumText(sum).font(.largeTitle.weight(.bold)).foregroundStyle(Theme.text)
                if let own = card.own { AltSum(sum: own) }
            }
            .accessibilityElement(children: .combine)
        }
        Card(fill: Theme.surface2) {
            Divided(card.rows) { CardLine(row: $0) }
        }
        .padding(.vertical, 14)
        if card.find, !card.canAnswer || model.desk == nil {
            Text(verbatim: "Ще не підтверджена. Підтвердити чи відхилити можна на Mac.")
                .font(.footnote)
                .foregroundStyle(Theme.textMute)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 2)
                .padding(.bottom, 14)
        }
    }

    /// «Вимкнути» стоїть там само, де «Відновити»: після відповіді Mac картка міняє одну на
    /// другу, а решта кнопок не зсувається.
    private func actions(_ card: RegularCard) -> some View {
        let desk = model.desk
        let done = desk?.notice?.good == true ? desk?.last : nil
        // Mac уже записав, а новий знімок ще їде (чи не доїхав): удруге просити нема чого.
        let restored = done == .restore(key) && card.restore != nil
        let gone = done == .switchOff(key) && card.canOff
        let still = restored || gone || desk?.action != nil
        return VStack(spacing: 10) {
            // Над кнопкою: під нижньою на малому екрані відповідь Mac лежала б за краєм шторки.
            // Знайденій і картці без дозволу він нічого не відповідає, тож місця в них немає.
            if let desk, card.canAnswer || card.canEdit || card.canOff || card.restore.map({ $0.why == nil }) ?? (desk.notice != nil) {
                NoticeLine(text: desk.notice?.text, good: done != nil, rest: hint(card))
            }
            if card.canAnswer, desk != nil {
                Button { answer(true) } label: {
                    Text(verbatim: desk?.action == .find(key, mine: true) ? "Додаю…" : "Це підписка")
                }
                .buttonStyle(Main())
                .disabled(still)
                .allowsHitTesting(seen)
                Button { answer(false) } label: {
                    Text(verbatim: desk?.action == .find(key, mine: false) ? "Відхиляю…" : "Це не підписка")
                }
                .buttonStyle(Quiet())
                .disabled(still)
                .allowsHitTesting(seen)
            }
            if let back = card.restore {
                if let why = back.why {
                    note(why)
                } else if desk == nil {
                    note("Чернетки не відкрилися: відновити звідси не можна")
                } else {
                    Button { back.asks ? pick(back.next) : restore(nil) } label: {
                        Text(verbatim: restored ? "Відновлено" : desk?.action == .restore(key) ? "Відновлюю…" : "Відновити")
                    }
                    .buttonStyle(Main())
                    .disabled(still)
                    .allowsHitTesting(seen)
                }
            }
            if card.canEdit, desk != nil {
                Button(action: change) { Text(verbatim: "Змінити") }
                    .buttonStyle(Quiet())
                    .disabled(still)
                    .allowsHitTesting(seen)
            }
            if card.canOff, desk != nil {
                Button { switchOff(card) } label: {
                    Text(verbatim: gone ? "Вимкнено" : desk?.action == .switchOff(key) ? "Вимикаю…" : "Вимкнути")
                }
                .buttonStyle(Quiet())
                .disabled(still)
                .allowsHitTesting(seen)
            }
            if let ops = card.ops {
                Button { show(card) } label: { Text(verbatim: ops) }.buttonStyle(Quiet())
            }
            Button { model.closeSheet() } label: { Text(verbatim: "Готово") }.buttonStyle(Quiet())
        }
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
    }

    private func hint(_ card: RegularCard) -> Phrase {
        if card.canAnswer {
            let text = "Відхилена перейде у «Вимкнені», звідти її можна повернути"
            return Phrase(text: text, hidden: text)
        }
        let text = switch card.restore {
        case .some(let back) where back.asks: "Спершу треба вказати дату наступного списання"
        case .some: "Повернеться до активних підписок"
        case nil: "Вимкнена перейде у «Вимкнені», звідти її можна повернути"
        }
        return Phrase(text: text, hidden: text)
    }

    private func answer(_ mine: Bool) {
        guard let desk = model.desk, let ledger = model.ledger else { return }
        Task { await desk.send(.find(key, mine: mine)) { try $0.prepareFind(ledger: ledger, key: key, mine: mine) } }
    }

    private func note(_ text: String) -> some View {
        Text(verbatim: text)
            .font(.footnote)
            .foregroundStyle(Theme.textMute)
            .multilineTextAlignment(.center)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, minHeight: 50)
    }

    private func show(_ card: RegularCard) {
        if card.byName {
            periods.show(period: .all, merchant: card.title)
        } else {
            periods.show(period: .all, regular: RegularKey(key: key, name: card.title))
        }
        tab = .ops
        model.closeSheet()
    }

    /// Свіжих списань немає, тож апка не знає, коли чекати наступного.
    private func pick(_ next: String?) {
        guard let ledger = model.ledger else { return }
        let back = { @MainActor in model.presentRegular(key, in: ledger, periods: periods, tab: $tab) }
        model.presentDay("Коли наступне списання?", ledger: ledger, iso: next, coming: true, back: back) { day in
            back()
            restore(day)
        }
    }

    private func change() {
        model.presentEntry(.subscription(key: key)) { [weak model, periods, $tab] in
            guard let model, let ledger = model.ledger else { return }
            model.presentRegular(key, in: ledger, periods: periods, tab: $tab)
        }
    }

    private func switchOff(_ card: RegularCard) {
        guard let ledger = model.ledger else { return }
        let back = { @MainActor in model.presentRegular(key, in: ledger, periods: periods, tab: $tab) }
        // Без цих слів «вимкнути» читається як «скасувати в сервісі», а гроші знімали б далі.
        let text = card.restore == nil
            ? "Апка перестане її рахувати. Сервіс зніматиме гроші й далі, доки ви не скасуєте підписку в ньому."
            : "Вона перейде із зупинених у «Вимкнені». Повернути її можна будь-коли."
        model.ask("Вимкнути «\(card.title)»?", text, yes: "Вимкнути", no: "Лишити", danger: true, back: back) {
            back()
            guard let desk = model.desk, let ledger = model.ledger else { return }
            Task { await desk.send(.switchOff(key)) { try $0.prepareSwitchOff(ledger: ledger, key: key) } }
        }
    }

    private func restore(_ next: String?) {
        guard let desk = model.desk, let ledger = model.ledger else { return }
        Task {
            await desk.send(.restore(key)) {
                try $0.prepareRestore(ledger: ledger, key: key, next: next, now: model.now)
            }
        }
    }
}
