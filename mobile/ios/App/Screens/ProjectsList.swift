import SwiftUI

extension ProjectFilter {
    static let choices: [(value: ProjectFilter, title: String)] = [
        (.all, "Усі"), (.active, "В роботі"), (.done, "Чекає оплати"), (.paid, "Оплачено"),
    ]
}

extension ProjectState {
    var dot: Color {
        switch self {
        case .active: Theme.textMute
        case .done: Theme.warn
        case .paid: Theme.success
        }
    }
}

/// Проєкти за клієнтом: підсумки, відбір і новий кошторис.
struct ProjectsList: View {
    let model: AppModel
    let ledger: Ledger
    let periods: Periods
    /// Звідки питали Mac: відповідь стоїть там, де натиснули.
    @State private var asked: Spot?
    @Environment(\.dynamicTypeSize) private var size

    private enum Spot { case retry, undo }

    var body: some View {
        let list = model.desk?.projects(ledger, periods.projects) ?? ledger.projects(filter: periods.projects, drafts: nil)
        if model.draftsBroken { broken }
        if let desk = model.desk { unconfirmed(desk) }
        totals(list.totals)
        if let note = list.lockedNote {
            Text(verbatim: "Зміни з телефона вимкнені. \(note)")
                .font(.footnote)
                .foregroundStyle(Theme.textMute)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, 12)
        } else if model.desk != nil {
            Button { model.presentNewEstimate(ledger) } label: { Text(verbatim: "Новий кошторис") }
                .buttonStyle(Quiet())
                .padding(.top, 12)
        }
        ChipRow(items: ProjectFilter.choices, selected: periods.projects) { periods.projects = $0 }
            .padding(.top, 22)
        if let note = list.emptyNote {
            NothingCard(text: note).padding(.top, 14)
        }
        ForEach(list.groups.indices, id: \.self) { index in
            group(list.groups[index]).padding(.top, index == 0 ? -10 : 0)
        }
        if let desk = model.desk { undo(desk) }
    }

    private func totals(_ cards: [TotalCard]) -> some View {
        Card(padding: 16) {
            VStack(alignment: .leading, spacing: 14) {
                ForEach(Array(stride(from: 0, to: cards.count, by: 2)), id: \.self) { at in
                    if at > 0 { Rule() }
                    // Не `Columns`: довгі назви проєктів розвели б цю пару на два поверхи.
                    let pair = size.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading, spacing: 14))
                        : AnyLayout(HStackLayout(alignment: .top, spacing: 16))
                    pair {
                        ForEach(cards[at..<min(at + 2, cards.count)], id: \.title) { card in
                            VStack(alignment: .leading, spacing: 1) {
                                Text(verbatim: card.title).font(.footnote).foregroundStyle(Theme.textMute)
                                SumText(card.sum).font(.title3.weight(.bold)).foregroundStyle(Theme.text)
                                PhraseText(card.sub)
                                    .font(.footnote)
                                    .foregroundStyle(Theme.textMute)
                                    .lineLimit(2)
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .accessibilityElement(children: .combine)
                        }
                    }
                }
            }
        }
    }

    private func group(_ group: ClientGroup) -> some View {
        Block(title: group.client) {
            Card {
                Divided(group.rows) { row in
                    Button { model.open(.estimate(row.key)) } label: {
                        RowLine(title: row.name, sub: row.unsaved ? "не збережено на Mac" : "\(row.stateLabel) · \(row.days)",
                                subInk: row.unsaved ? Theme.warn : Theme.textMute)
                        {
                            CatDot(row.state.dot)
                        } tail: {
                            SideColumn { SumText(row.usd) } note: {
                                if let uah = row.uah { SumText(uah) }
                            }
                        }
                    }
                    .buttonStyle(RowPress())
                    .accessibilityHint(Text(verbatim: "Відкриває кошторис"))
                }
            }
        }
    }

    // MARK: - Невідоме й скасування

    @ViewBuilder private func unconfirmed(_ desk: Desk) -> some View {
        let rows = desk.unconfirmed(ledger)
        let answer = asked == .retry ? desk.notice : nil
        if !rows.isEmpty || answer != nil || asked == .retry && desk.action != nil {
            Card {
                VStack(alignment: .leading, spacing: 4) {
                    Text(verbatim: "Mac не підтвердив").font(.headline).foregroundStyle(Theme.text)
                    Text(verbatim: "Звʼязок урвався, поки зміна летіла, тож невідомо, чи вона дійшла.")
                        .font(.footnote)
                        .foregroundStyle(Theme.textMute)
                }
                .fixedSize(horizontal: false, vertical: true)
                .padding(16)
                ForEach(rows, id: \.handle) { row in
                    Rule()
                    let flying = desk.action == .retry(row.handle)
                    ActionLine(title: row.title, sub: flying ? "Повторюю…" : "Повторити чи відкинути") {
                        model.presentRetry(row) {
                            asked = .retry
                            Task {
                                let sent = await desk.send(.retry(row.handle)) { try $0.retry(handle: row.handle) }
                                // Файл виставленого рахунку приходить раз, саме з цією відповіддю.
                                guard let sent, sent.kind == .done, sent.total != nil else { return }
                                model.presentIssued(sent)
                                periods.part = .bills
                            }
                        }
                    }
                    .disabled(desk.action != nil)
                }
                if asked == .retry {
                    NoticeLine(text: answer?.text, good: answer?.good ?? false).padding(.horizontal, 16).padding(.bottom, 12)
                }
            }
            .padding(.bottom, 14)
        }
    }

    @ViewBuilder private func undo(_ desk: Desk) -> some View {
        let answer = asked == .undo ? desk.notice : nil
        let undo = desk.undo(ledger)
        let why = desk.action == nil ? undo?.blocked : nil
        let off = desk.action != nil || undo == nil || why != nil
        // І поки летить: блок у самому низу, без нього список підстрибнув би на його висоту.
        if undo != nil || answer != nil || desk.action == .undo {
            VStack(spacing: 8) {
                Button {
                    guard let undo else { return }
                    model.ask("Скасувати останню зміну?", "\(undo.title). \(undo.text)",
                              yes: "Скасувати зміну", no: "Лишити як є")
                    {
                        asked = .undo
                        Task { await desk.send(.undo) { try $0.prepareUndo(ledger: ledger) } }
                    }
                } label: {
                    Text(verbatim: desk.action == .undo && answer == nil ? "Скасовую…" : "Скасувати останню зміну")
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

    private var broken: some View {
        Card(padding: 16) {
            VStack(alignment: .leading, spacing: 10) {
                Text(verbatim: "Чернетки не відкрилися").font(.headline).foregroundStyle(Theme.text)
                Text(verbatim: "Файл із незбереженими кошторисами пошкоджений. На Mac усе ціле. Поки файл тут, змінювати щось із телефона не можна.")
                    .font(.footnote)
                    .foregroundStyle(Theme.textMute)
                Button {
                    model.ask("Стерти чернетки?", "Незбережені кошториси з цього телефона зникнуть. На Mac нічого не зміниться.",
                              yes: "Стерти чернетки", no: "Не стирати", danger: true)
                    {
                        Task { await model.eraseBrokenDrafts() }
                    }
                } label: { Text(verbatim: "Стерти чернетки") }
                    .buttonStyle(Quiet())
            }
            .fixedSize(horizontal: false, vertical: true)
        }
        .padding(.bottom, 14)
    }
}
