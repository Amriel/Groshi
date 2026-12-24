import SwiftUI

// Сторінки «Інвестицій» для перегляду: що міняти, лишається на Mac.

/// Вибір угорі сторінки; один пункт вибором не є.
private struct Choice: View {
    let titles: [String]
    @Binding var at: Int

    var body: some View {
        if titles.count > 1 {
            Segments(items: Array(titles.indices), selected: min(at, titles.count - 1), title: { titles[$0] },
                     small: true) { at = $0 }
                .background(Theme.surface3, in: RoundedRectangle(cornerRadius: 16))
                .padding(.bottom, 14)
        }
    }
}

struct FootNote: View {
    let text: String

    var body: some View {
        Text(verbatim: text)
            .font(.footnote)
            .foregroundStyle(Theme.textMute)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 2)
            .padding(.top, 10)
    }
}

private extension Array {
    /// Після оновлення даних пунктів може стати менше.
    func near(_ at: Int) -> Element? { indices.contains(at) ? self[at] : last }
}

struct DivsPage: View {
    let model: AppModel
    let ledger: Ledger
    /// `nil` — вікно, яке назвав міст.
    @State private var window: Int?
    /// `nil` — остання виплата.
    @State private var month: String?
    @Environment(\.rehearsal) private var rehearsal

    var body: some View {
        let divs = ledger.divs(now: model.now)
        PageFrame(title: "Дивіденди", back: model.closePage) {
        } middle: {
            if let divs {
                let at = window ?? Int(divs.start)
                Choice(titles: divs.windows.map(\.title), at: Binding { at } set: { window = $0 })
                if let tab = divs.windows.near(at) {
                    paid(tab)
                } else {
                    NothingCard(text: "Виплат у звіті брокера ще немає")
                }
                ahead(divs)
            }
        } foot: {
        }
        .onAppear { if rehearsal.choice > 0 { window = rehearsal.choice } }
    }

    @ViewBuilder private func paid(_ tab: DivTab) -> some View {
        SummaryCard(label: "Отримано", total: tab.total, alt: tab.totalAlt) {
            VStack(alignment: .leading, spacing: 2) {
                ForEach(tab.facts.indices, id: \.self) { SumText(tab.facts[$0].sum, suffix: tab.facts[$0].text) }
            }
        }
        let shown = month.flatMap { month in tab.bars.first { $0.ym == month }?.ym } ?? tab.latest
        if let shown {
            Block(title: "По місяцях") {
                Card(padding: 16) {
                    MonthColumns(bars: tab.bars.map { bar in
                        MonthColumns.Bar(ym: bar.ym, short: bar.short, year: bar.year, spoken: bar.spoken,
                                         sticks: [(bar.height, Theme.success)])
                    }, selected: shown) { month = $0 }
                    if let card = ledger.divMonth(now: model.now, ym: shown) { who(card).modifier(KeepsHeight()) }
                }
            }
        }
        Block(title: "Хто платить") {
            Card { Divided(tab.who) { BarLine(bar: $0) } }
        }
    }

    private func who(_ card: DivMonthCard) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            TitleAmount {
                Text(verbatim: card.title).font(.subheadline.weight(.semibold))
                SumText(card.sum).font(.subheadline.weight(.semibold))
            }
            .foregroundStyle(Theme.text)
            ForEach(card.rows.indices, id: \.self) { index in
                TitleAmount {
                    Text(verbatim: card.rows[index].symbol)
                    SumText(card.rows[index].sum)
                }
                .font(.footnote)
                .foregroundStyle(Theme.textDim)
            }
        }
        .padding(.top, 12)
    }

    @ViewBuilder private func ahead(_ divs: Divs) -> some View {
        if !divs.next.isEmpty || divs.ahead != nil {
            Block(title: "Очікується") {
                if !divs.next.isEmpty {
                    Card {
                        Divided(divs.next) { next in
                            RowLine(title: next.symbol, sub: next.date) {} tail: { SumText(next.sum) }
                        }
                    }
                }
                if let ahead = divs.ahead {
                    PhraseText(ahead).font(.footnote).foregroundStyle(Theme.textMute).padding(.horizontal, 2)
                }
            }
        }
    }
}

struct SplitPage: View {
    let model: AppModel
    let ledger: Ledger
    @State private var at = 0
    @Environment(\.rehearsal) private var rehearsal

    var body: some View {
        let split = ledger.portSplit(now: model.now)
        PageFrame(title: "Розподіл паперів", back: model.closePage) {
        } middle: {
            if let split {
                Choice(titles: split.tabs.map(\.title), at: $at)
                if let tab = split.tabs.near(at) {
                    Card { Divided(tab.bars) { BarLine(bar: $0) } }
                } else {
                    NothingCard(text: "Паперів немає")
                }
                // Цілі ставлять позиціям, а не країнам чи валютам.
                if at == 0, !split.tabs.isEmpty {
                    if split.steps.isEmpty {
                        FootNote(text: split.note)
                    } else {
                        Block(title: "До цілей") {
                            Card {
                                Divided(split.steps) { step in RowLine(title: step.title) {} tail: { SumText(step.sum) } }
                            }
                            FootNote(text: split.note)
                        }
                    }
                }
            }
        } foot: {
        }
        .onAppear { at = rehearsal.choice }
    }
}

struct GoalPage: View {
    let model: AppModel
    let ledger: Ledger

    var body: some View {
        let goal = ledger.goal(now: model.now)
        PageFrame(title: "Ціль портфеля", back: model.closePage) {
        } middle: {
            if let goal {
                Card(padding: 16) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: "Зібрано").font(.footnote).foregroundStyle(Theme.textMute)
                        Text(verbatim: goal.doneText).font(.largeTitle.weight(.bold)).foregroundStyle(Theme.text)
                        PhraseText(goal.target).font(.footnote).foregroundStyle(Theme.textMute)
                    }
                    .accessibilityElement(children: .combine)
                    Meter(share: goal.done).padding(.vertical, 8)
                    Text(verbatim: goal.when)
                        .font(.subheadline)
                        .foregroundStyle(Theme.text)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Card { Divided(goal.rows) { CardLine(row: $0) } }.padding(.top, 14)
                Block(title: goal.horizon) {
                    Card(padding: 16) {
                        if let curve = ledger.curve(now: model.now, of: .goal) {
                            CurveView(ledger: ledger, now: model.now, of: .goal, curve: curve)
                        }
                        PhraseText(goal.horizonText)
                            .font(.footnote)
                            .foregroundStyle(Theme.textMute)
                            .padding(.top, 12)
                    }
                    FootNote(text: "Це план за вашими припущеннями, а не обіцянка. Змінити ціль можна на Mac.")
                }
            } else {
                NothingCard(text: "Ціль ставлять на Mac")
            }
        } foot: {
        }
    }
}

struct TaxesPage: View {
    let model: AppModel
    let ledger: Ledger
    @State private var at = 0
    @Environment(\.rehearsal) private var rehearsal

    var body: some View {
        let taxes = ledger.taxes(now: model.now)
        PageFrame(title: "Податки", back: model.closePage) {
        } middle: {
            if let taxes, let year = taxes.years.near(at) {
                if taxes.years.count > 1 {
                    // Років може бути багато: ряд гортається вбік.
                    ChipRow(items: taxes.years.indices.map { ($0, taxes.years[$0].year) }, selected: at) { at = $0 }
                        .padding(.bottom, 14)
                }
                SummaryCard(label: "Орієнтовно за \(year.year) рік", total: year.total, alt: year.totalAlt) {}
                Card { Divided(year.rows) { TaxLine(row: $0) } }.padding(.top, 14)
                FootNote(text: year.note)
                if !taxes.realized.isEmpty {
                    Block(title: "Результат продажів") {
                        Card { Divided(taxes.realized) { BarLine(bar: $0) } }
                        if let wins = taxes.wins { FootNote(text: wins) }
                    }
                }
            } else {
                NothingCard(text: "Виплат і продажів ще не було")
            }
        } foot: {
        }
        .onAppear { at = rehearsal.choice }
    }
}

struct TaxLine: View {
    let row: TaxRow

    var body: some View {
        RowLine(title: row.title, sub: row.sub.isEmpty ? nil : row.sub, lines: 3,
                ink: row.inner ? Theme.textDim : Theme.text) {
            if row.inner { Color.clear.frame(width: 4, height: 1) }
        } tail: {
            SumText(row.sum)
        }
    }
}

struct WatchPage: View {
    let model: AppModel
    let ledger: Ledger

    var body: some View {
        let list = ledger.watch()
        PageFrame(title: "Стежу", back: model.closePage) {
        } middle: {
            if list.isEmpty {
                NothingCard(text: "Папери додають на Mac")
            } else {
                Card { Divided(list) { WatchLine(row: $0) } }
                FootNote(text: "Додати папір чи ціну входу можна на Mac.")
            }
        } foot: {
        }
    }
}

private struct WatchLine: View {
    let row: WatchRow
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        TitleAmount(stacked: size.isAccessibilitySize) {
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: row.symbol).font(.subheadline.weight(.semibold)).foregroundStyle(Theme.text)
                Group {
                    if !row.name.isEmpty { Text(verbatim: row.name).lineLimit(size.isAccessibilitySize ? 3 : 1) }
                    if !row.range.isEmpty { Text(verbatim: row.range).monospacedDigit() }
                }
                .font(.footnote)
                .foregroundStyle(Theme.textMute)
            }
            SideColumn {
                if let price = row.price {
                    SumText(price)
                } else {
                    Text(verbatim: "ще без ціни").foregroundStyle(Theme.textMute)
                }
            } note: {
                if let day = row.day { SumText(day, suffix: "за день") }
                if let target = row.target { SumText(target, suffix: "") }
            }
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(Theme.text)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .frame(maxWidth: .infinity, minHeight: 56, alignment: .leading)
        .accessibilityElement(children: .combine)
    }
}
