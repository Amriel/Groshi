import SwiftUI

private struct OpsAsk: Equatable {
    let ledger: ObjectIdentifier
    let filter: OpFilter
    let query: String
    let step: Int64
    let period: Period
    let cat: String?
    let sub: String?
    let merchant: String?
    let regular: String?
    let counted: Bool
    let sort: OpSort
    let ascending: Bool
}

struct OpsScreen: View {
    let model: AppModel
    let ledger: Ledger
    let periods: Periods
    @Binding var tab: Tab
    @Environment(\.shownReach) private var reach
    @Environment(\.rehearsal) private var rehearsal
    @Environment(\.dynamicTypeSize) private var size
    // Пошук лише тут: замикання прибирає екран, і набране зникає з ним.
    @State private var typed: String?
    @State private var picked: OpFilter?
    @State private var feed = Latest<OpsAnswer>()
    /// Коротший підсумок не підсмикує список угору.
    @State private var sumHeight: CGFloat = 0
    @State private var place = ScrollPosition()
    @State private var rehearsed = false
    @FocusState private var focused: Bool

    var body: some View {
        let query = typed ?? rehearsal.query
        let filter = picked ?? rehearsal.filter
        let period = periods.ops
        let cat = periods.cat
        let ask = OpsAsk(ledger: ObjectIdentifier(ledger), filter: filter, query: query, step: opsStep(model.now),
                         period: period, cat: cat, sub: periods.sub, merchant: periods.merchant,
                         regular: periods.regular?.key, counted: periods.counted, sort: periods.sort, ascending: periods.ascending)
        let answer = feed.value
        ScreenScroll {
            ScreenHead(title: "Операції", fresh: ledger.status(now: model.now, reach: reach).bank)
            LazyVStack(alignment: .leading, spacing: 0, pinnedViews: [.sectionHeaders]) {
                Section {
                    OpsFilters(filter: Binding(get: { filter }, set: { (picked, periods.counted) = ($0, false) }),
                               chips: chips, pickCat: cat == nil && answer?.noOps != true ? { pickCat() } : nil)
                    summary(answer?.list.sum)
                    if let answer {
                        // Увесь список однією карткою будував би тисячі рядків разом.
                        if let rows = answer.flat {
                            ForEach(rows, id: \.id) { row in
                                OpsFlatRow(row: row, first: row.id == rows.first?.id, last: row.id == rows.last?.id) {
                                    open(row, in: answer.ledger)
                                }
                            }
                        } else {
                            ForEach(answer.days, id: \.key) { day in
                                OpsDay(day: day) { open($0, in: answer.ledger) }
                            }
                        }
                    }
                    if let text = OpsAnswer.emptyText(answer) {
                        OpsNote(text: text).padding(.vertical, 40)
                        if answer?.offersAll == true {
                            Button("Увесь час") { periods.ops = .all }
                                .buttonStyle(Quiet())
                        }
                    } else if period == .all, chips.isEmpty, periods.plainOrder, let first = answer?.span.first, answer?.days.isEmpty == false {
                        OpsNote(text: first).padding(.top, 24)
                    }
                } header: {
                    OpsBar(query: Binding(get: { query }, set: { (typed, periods.counted) = ($0, false) }), focused: $focused,
                           period: ledger.periodTitle(now: model.now, period: period), pick: { pickPeriod() })
                }
            }
        }
        .scrollPosition($place)
        .scrollDismissesKeyboard(.immediately)
        // Нагору — лише від дії людини; нові дані місця не зсувають.
        .onChange(of: filter) { place.scrollTo(y: 0) }
        .onChange(of: query) { place.scrollTo(y: 0) }
        .onChange(of: period) { place.scrollTo(y: 0) }
        .onChange(of: cat) { place.scrollTo(y: 0) }
        .onChange(of: periods.sub) { place.scrollTo(y: 0) }
        .onChange(of: periods.merchant) { place.scrollTo(y: 0) }
        .onChange(of: periods.regular) { place.scrollTo(y: 0) }
        .onChange(of: periods.sort) { place.scrollTo(y: 0) }
        .onChange(of: periods.ascending) { place.scrollTo(y: 0) }
        // Перехід за відбором із картки: набране й фільтр сховали б частину обіцяного.
        .onChange(of: periods.jump) {
            (typed, picked, focused) = ("", .all, false)
            place.scrollTo(y: 0)
        }
        .onChange(of: size) { sumHeight = 0 }
        .onChange(of: ask, initial: true) { old, new in
            let ledger = ledger
            let now = model.now
            feed.ask(pause: old.query == new.query ? nil : .milliseconds(150)) {
                OpsAnswer(ledger: ledger, now: now, filter: new.filter, query: new.query, period: new.period,
                          cat: new.cat, sub: new.sub, merchant: new.merchant, regular: new.regular,
                          counted: new.counted, sort: new.sort, ascending: new.ascending)
            }
        }
        .onChange(of: feed.value) { rehearse() }
        .task { if rehearsal.focus { focused = true } }
    }

    private func summary(_ sum: OpsSum?) -> some View {
        // На великому шрифті кнопка поруч стиснула б підсумок у стовпчик по слову.
        let row = size.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading, spacing: 8))
            : AnyLayout(HStackLayout(alignment: .top, spacing: 12))
        return row {
            VStack(alignment: .leading, spacing: 2) {
                if let sum {
                    PhraseText(sum.title)
                        .foregroundStyle(Theme.textDim)
                    Text(verbatim: sum.count)
                        .monospacedDigit()
                        .foregroundStyle(Theme.textMute)
                }
            }
            .font(.footnote.weight(.semibold))
            // Найбільший шрифт інакше віддав би підсумку весь екран замість списку.
            .dynamicTypeSize(...DynamicTypeSize.accessibility2)
            .padding(.horizontal, 2)
            .accessibilityElement(children: .combine)
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { sumHeight = max(sumHeight, $0) }
            .frame(maxWidth: .infinity, minHeight: max(sumHeight, 36), alignment: .topLeading)
            HStack(spacing: 8) {
                OrderButton(periods: periods) {
                    focused = false
                    model.presentOrder(periods)
                }
                if ledger.canEdit(), model.desk != nil {
                    AddButton {
                        focused = false
                        model.presentEntry(.cash)
                    }
                }
            }
        }
        .padding(.top, 14)
    }

    private var chips: [OpsChip] {
        let periods = periods
        var list: [OpsChip] = []
        if let cat = periods.cat {
            list.append(OpsChip(name: cat, spoken: "Прибрати категорію \(cat)") { periods.dropCat() })
        }
        if let sub = periods.sub {
            list.append(OpsChip(name: subName(sub), spoken: "Прибрати підкатегорію \(subName(sub))") { periods.dropSub() })
        }
        if let merchant = periods.merchant {
            list.append(OpsChip(name: merchant, spoken: "Прибрати мерчанта \(merchant)") { periods.dropMerchant() })
        }
        if let regular = periods.regular {
            list.append(OpsChip(name: regular.name, spoken: "Прибрати підписку \(regular.name)") { periods.regular = nil })
        }
        return list
    }

    private func open(_ row: OpRow, in ledger: Ledger) {
        focused = false
        model.desk?.dismissNotice()
        model.presentOp(row.id, in: ledger, periods: periods, tab: $tab)
    }

    private func pickPeriod(years: Bool = false) {
        focused = false
        let periods = periods
        model.presentPeriod(ledger: ledger, current: periods.ops, years: years) { periods.ops = $0 }
    }

    private func pickCat() {
        focused = false
        model.presentCats(periods, in: ledger)
    }

    /// Шторка на знімках у симуляторі: лише після першої відповіді.
    private func rehearse() {
        guard !rehearsed, let answer = feed.value else { return }
        rehearsed = true
        switch rehearsal.sheet {
        case "op": if let row = answer.days.first?.rows.first { open(row, in: answer.ledger) }
        case "period": pickPeriod()
        case "periodMonths": pickPeriod(years: true)
        case "order": model.presentOrder(periods)
        case "cats": pickCat()
        default: break
        }
    }
}
