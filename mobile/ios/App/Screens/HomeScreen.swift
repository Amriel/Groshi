import SwiftUI

struct HomeScreen: View {
    let model: AppModel
    let ledger: Ledger
    let periods: Periods
    @Binding var tab: Tab
    @Environment(\.shownReach) private var reach
    @Environment(\.rehearsal) private var rehearsal
    @State private var place: ScrollPosition

    init(model: AppModel, ledger: Ledger, periods: Periods, tab: Binding<Tab>) {
        (self.model, self.ledger, self.periods, _tab) = (model, ledger, periods, tab)
        // Повернення з «Операцій» — до того самого рядка, а не на початок сторінки.
        _place = State(initialValue: ScrollPosition(y: periods.homeTop))
    }

    var body: some View {
        // Тіло читає лише `now` і знімок: око, рух і тема не перераховують «Огляд».
        let home = ledger.home(now: model.now)
        let fresh = ledger.status(now: model.now, reach: reach).bank
        ScrollViewReader { proxy in
            ScreenScroll {
                ScreenHead(title: "Огляд", fresh: fresh)
                HomeContent(model: model, ledger: ledger, periods: periods, home: home, tab: $tab) {
                    place.scrollTo(y: $0)
                }
            }
            .scrollPosition($place)
            .onScrollGeometryChange(for: CGFloat.self) { max(0, $0.contentOffset.y + $0.contentInsets.top) } action: {
                periods.homeTop = $1
            }
            // Лише знімки симулятора.
            .task {
                guard let at = rehearsal.at else { return }
                try? await Task.sleep(for: .milliseconds(300))
                proxy.scrollTo(at, anchor: .top)
            }
        }
    }
}

private struct HomeContent: View {
    let model: AppModel
    let ledger: Ledger
    let periods: Periods
    let home: Home
    @Binding var tab: Tab
    let scroll: (CGFloat) -> Void
    @Environment(\.rehearsal) private var rehearsal
    @Environment(\.dynamicTypeSize) private var size
    @Environment(\.hideSums) private var hidden
    @Environment(\.accessibilityReduceMotion) private var still
    /// Нижній край видимого в координатах сторінки; не стан, бо міняється на кожен кадр гортання.
    @State private var seen = Seen()
    @State private var pin = Pin()
    /// Коротший місяць не має зменшувати сторінку: інакше внизу вона підʼїхала б.
    @State private var tallest: CGFloat = 0
    /// Те саме для картки місяця: порівняння буває на один рядок і на два.
    @State private var tallestMonth: CGFloat = 0

    var body: some View {
        let (index, card) = shown()
        VStack(alignment: .leading, spacing: 0) {
            capital
            if !home.alerts.isEmpty { attention }
            if let card {
                PeriodRow(current: period(card)) { periods.home = $0 }.padding(.top, 16).id("period")
                month(card, index).id("month")
            }
            // Прогноз — лише про поточний місяць.
            if index == 0, let forecast = ledger.forecast(now: model.now) {
                ForecastBlock(forecast: forecast).id("forecast")
            }
            if !home.next.isEmpty {
                Block(title: "Найближчі платежі") {
                    Card { Divided(home.next) { PayLine(row: $0) } }
                }
            }
            if let fop = ledger.fop(now: model.now) { FopBlock(model: model, fop: fop).id("fop") }
            if let card {
                categories(card, index).id("cats")
                merchants(card).id("shops")
                months(card)
            }
        }
        .coordinateSpace(.named("home"))
        // Власна висота: інакше підлога нижче стискала б рядки, і вони зсувались би на 1–3 pt.
        .fixedSize(horizontal: false, vertical: true)
        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { tallest = max(tallest, $0) }
        .frame(minHeight: tallest, alignment: .top)
        .onGeometryChange(for: CGFloat.self) { $0.bounds(of: .scrollView)?.maxY ?? 0 } action: { seen.bottom = $0 }
        // Інший період згортає розгорнуте: довгий порожній хвіст не тримаємо.
        .onChange(of: periods.home) { tallest = seen.bottom }
        .onChange(of: size) {
            tallest = 0
            tallestMonth = 0
        }
        .task {
            if let card { rehearse(card) }
            if rehearsal.sheet?.hasPrefix("period") == true, let card {
                pickPeriod(card, years: rehearsal.sheet == "periodMonths")
            }
            if rehearsal.sheet == "accounts" { model.presentAccounts(in: ledger) }
            if let back = rehearsal.pick, let card {
                try? await Task.sleep(for: .milliseconds(500))
                let bars = ledger.monthBars()
                if bars.indices.contains(bars.count - 1 - back) { pick(bars[bars.count - 1 - back].ym, card) }
            }
        }
    }

    /// Картка вибраного періоду; номер — лише для місяців, які гортаються стрілками.
    private func shown() -> (Int?, MonthCard?) {
        var index: Int?
        switch periods.home {
        case nil:
            let last = home.months.count - 1
            index = last < 0 ? nil : min(max(0, rehearsal.month), last)
        case .month(let ym): index = home.months.firstIndex { $0.ym == ym }
        default: break
        }
        if let index { return (index, home.months[index]) }
        return (nil, periods.home.map { ledger.periodCard(now: model.now, period: $0) })
    }

    /// Період картки словами моста: `nil` у стані означає поточний місяць.
    private func period(_ card: MonthCard) -> Period {
        periods.home ?? .month(ym: card.ym)
    }

    private func pickPeriod(_ card: MonthCard, years: Bool = false) {
        let periods = periods
        let current = period(card)
        // Той самий місяць, вибраний ще раз, не має згортати розгорнуте.
        model.presentPeriod(ledger: ledger, current: current, years: years) {
            if $0 != current { periods.home = $0 }
        }
    }

    // MARK: - Розгортання

    private func flip<Key: Hashable>(_ key: Key, _ set: ReferenceWritableKeyPath<Periods, Set<Key>>) {
        // Згортання вкорочує сторінку: без підлоги на видимий край рядки вище поїхали б униз.
        tallest = seen.bottom
        withAnimation(still ? nil : .easeInOut(duration: 0.2)) {
            periods[keyPath: set].formSymmetricDifference([key])
        }
    }

    private func openOp(_ row: OpRow) {
        // «Операцію видалено» з попередньої картки читалося б тут про цю.
        model.desk?.dismissNotice()
        model.presentOp(row.id, in: ledger, periods: periods, tab: $tab)
    }

    private func showAll(_ card: MonthCard, cat: String? = nil, sub: String? = nil, merchant: String? = nil) {
        periods.show(period: period(card), cat: cat, sub: sub, merchant: merchant, counted: true)
        tab = .ops
    }

    /// Розгорнуте для знімків симулятора.
    private func rehearse(_ card: MonthCard) {
        let period = period(card)
        switch rehearsal.open {
        case "cat", "sub":
            guard let cat = card.cats.first?.name else { return }
            periods.openCats = [cat]
            if rehearsal.open == "sub", let sub = periods.drill.category(ledger, period, cat).subs.first {
                periods.openSubs = [SubKey(cat: cat, sub: sub.name)]
            }
        case "shop":
            if let shop = periods.drill.merchants(ledger, period).first { periods.openShops = [shop.name] }
        default: break
        }
    }

    // MARK: - Капітал

    private var capital: some View {
        Card(padding: 16) {
            Text(verbatim: "Капітал").font(.footnote).foregroundStyle(Theme.textMute).padding(.bottom, 2)
            SumText(home.capital)
                .font(.largeTitle.weight(.bold))
                .foregroundStyle(Theme.text)
            if let alt = home.capitalAlt { AltSum(sum: alt) }
            if let change = home.change {
                SumText(change.sum, suffix: change.since)
                    .font(.footnote)
                    .foregroundStyle(Theme.textMute)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.top, 2)
            }
            if !home.spark.isEmpty {
                CapitalChart(dots: home.spark, spoken: home.sparkSpoken, from: home.sparkFrom, to: home.sparkTo)
                    .padding(.top, 4)
            }
            if !home.parts.isEmpty {
                split
                legend
            }
        }
    }

    private var split: some View {
        GeometryReader { space in
            let gaps = CGFloat(max(0, home.parts.count - 1)) * 2
            HStack(spacing: 2) {
                ForEach(home.parts, id: \.name) { part in
                    Theme.slot(part.slot).frame(width: max(0, space.size.width - gaps) * part.share)
                }
            }
        }
        .frame(height: 10)
        .background(Theme.surface)
        .clipShape(Capsule())
        .padding(.top, 14)
        .padding(.bottom, 2)
        .accessibilityHidden(true)
    }

    /// Куди веде частина капіталу; без свого екрана вона не кнопка.
    private func destination(_ part: CapPart) -> (() -> Void)? {
        switch part.name {
        case "Банк" where !ledger.accounts().isEmpty: { model.presentAccounts(in: ledger) }
        case "Інвестиції": { tab = .port }
        default: nil
        }
    }

    /// Рядок на кожну частину: зона дотику ≥ 44 pt, а суми й стрілки стоять в один стовпчик.
    private var legend: some View {
        let stacked = size.isAccessibilitySize
        return VStack(spacing: 0) {
            ForEach(home.parts, id: \.name) { part in
                let open = destination(part)
                let line = HStack(alignment: stacked ? .top : .center, spacing: 7) {
                    // На великому шрифті назва й сума — два рядки: крапка біля першого.
                    CatDot(slot: part.slot).padding(.top, stacked ? 18 : 0)
                    TitleAmount(stacked: stacked) {
                        Text(verbatim: part.name).foregroundStyle(Theme.textDim)
                        SumText(part.sum).fontWeight(.semibold).foregroundStyle(Theme.text)
                            .frame(maxWidth: .infinity, alignment: stacked ? .leading : .trailing)
                    }
                    // Місце під стрілку є в кожному рядку: інакше суми не рівнялися б.
                    Arrow(open: false).opacity(open == nil ? 0 : 1).padding(.top, stacked ? 14 : 0)
                }
                .font(.footnote)
                .padding(.vertical, stacked ? 6 : 0)
                .frame(minHeight: 44)
                .contentShape(Rectangle())
                .accessibilityElement(children: .combine)
                if let open {
                    Button(action: open) { line }.buttonStyle(RowPress())
                } else {
                    line
                }
            }
        }
        .padding(.bottom, -10)
    }

    // MARK: - Увага

    private var attention: some View {
        Block(title: "Потребує уваги") {
            Card {
                Divided(home.alerts) { alert in
                    Button {
                        if alert.kind == .invoice {
                            periods.part = .bills
                            tab = .bills
                        } else {
                            model.presentSettings()
                        }
                    } label: {
                        RowLine(title: alert.title, sub: alert.sub) {
                            CatDot(alert.kind == .invoice ? Theme.danger : Theme.warn)
                        } tail: {
                            if let sum = alert.sum { SumText(sum) }
                        }
                    }
                    .buttonStyle(RowPress())
                }
            }
        }
    }

    // MARK: - Місяць

    private func show(_ index: Int) {
        guard home.months.indices.contains(index) else { return }
        periods.home = .month(ym: home.months[index].ym)
    }

    private func swipe(_ index: Int?) -> SideSwipe {
        let there = { (right: Bool) in index.map { right ? $0 + 1 : $0 - 1 } }
        // На поточному місяці рух ліворуч веде вже до «Операцій».
        return SideSwipe { right in there(right).map(home.months.indices.contains) ?? false } act: { right in
            if let index = there(right) { show(index) }
        }
    }

    private func arrow(_ name: String, _ label: String, to index: Int?) -> some View {
        let there = index.map(home.months.indices.contains) ?? false
        return Button { if let index { show(index) } } label: {
            Image(systemName: name)
                .font(.system(size: 15, weight: .semibold))
                .foregroundStyle(there ? Theme.textDim : Theme.textMute.opacity(0.35))
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!there)
        .accessibilityLabel(Text(verbatim: label))
    }

    private func month(_ card: MonthCard, _ index: Int?) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            // На великому шрифті поруч зі стрілками назва рвалася б посеред слова.
            TitleAmount(stacked: size.isAccessibilitySize) {
                PeriodButton(title: card.title, sample: "Листопад 2026", font: .headline) { pickPeriod(card) }
                    .accessibilityAddTraits(.isHeader)
                    .frame(maxWidth: .infinity, alignment: .leading)
                // Стрілки праворуч: поруч із назвою вони їздили б за її довжиною.
                HStack(spacing: 0) {
                    if let days = card.days {
                        Text(verbatim: days).font(.footnote).monospacedDigit().foregroundStyle(Theme.textMute)
                            .padding(.trailing, 6)
                    }
                    arrow("chevron.left", "Попередній місяць", to: index.map { $0 + 1 })
                    arrow("chevron.right", "Наступний місяць", to: index.map { $0 - 1 })
                }
                .padding(.trailing, -14)
            }
            .padding(.horizontal, 2)
            .padding(.bottom, 8)
            Card(padding: 16) {
                VStack(alignment: .leading, spacing: 0) {
                    Columns {
                        figure("Витрати", card.exp)
                        figure("Надходження", card.inc)
                    }
                    if let fill = card.fill {
                        PaceBar(fill: fill, mark: card.mark)
                            .padding(.top, 12)
                            .padding(.bottom, 8)
                    }
                    if let pace = card.pace {
                        PhraseText(pace).font(.footnote).foregroundStyle(Theme.textMute)
                            .padding(.top, card.fill == nil ? 10 : 0)
                    }
                    VStack(alignment: .leading, spacing: 0) {
                        more(periods.drill.summary(ledger, period(card)))
                    }
                    .id("more")
                }
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: {
                    tallestMonth = max(tallestMonth, $0)
                }
                .frame(minHeight: tallestMonth, alignment: .top)
            }
            .contentShape(Rectangle())
            .gesture(swipe(index))
        }
        .padding(.top, 6)
    }

    private func figure(_ name: String, _ sum: Sum) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(verbatim: name).font(.footnote).foregroundStyle(Theme.textMute).lineLimit(1)
                .minimumScaleFactor(0.7)
            SumText(sum).font(.title2.weight(.bold)).foregroundStyle(Theme.text)
        }
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder private func more(_ more: PeriodMore) -> some View {
        Rule().padding(.vertical, 12)
        Columns {
            if let net = more.net { figure("Чистий потік", net) }
            // Пояснення — під своєю цифрою: на всю ширину воно читалося як про чистий потік.
            VStack(alignment: .leading, spacing: 4) {
                figure("У середньому", more.average)
                PhraseText(more.averageNote)
                    .font(.footnote)
                    .foregroundStyle(Theme.textMute)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    // MARK: - Графік місяців

    @ViewBuilder private func months(_ card: MonthCard) -> some View {
        let bars = ledger.monthBars()
        if !bars.isEmpty {
            MonthChart(bars: bars, selected: card.ym) { pick($0, card) }
                .id("months")
                .onGeometryChange(for: CGFloat.self) { $0.frame(in: .named("home")).minY } action: {
                    if let held = pin.held { scroll(max(0, held.top + $0 - held.chart)) }
                    pin.chart = $0
                }
        }
    }

    /// Вміст над графіком міняє висоту разом із місяцем: гортаємо на ту саму різницю,
    /// щоб графік не тікав з-під пальця.
    private func pick(_ ym: String, _ card: MonthCard) {
        guard ym != card.ym else { return }
        pin.held = (periods.homeTop, pin.chart)
        periods.pickMonth(ym, current: home.months.first?.ym)
        Task {
            try? await Task.sleep(for: .milliseconds(300))
            pin.held = nil
        }
    }

    private func categories(_ card: MonthCard, _ index: Int?) -> some View {
        let rows = periods.allCats ? card.cats : Array(card.cats.prefix(5))
        return Block(title: "Куди йдуть гроші", note: card.title.lowercased()) {
            Card(padding: 16) {
                if rows.isEmpty {
                    Text(verbatim: "Витрат немає").font(.subheadline).foregroundStyle(Theme.textMute)
                }
                // Відступ усередині кнопки, а не між ними: так зона дотику ≥ 44 pt.
                VStack(alignment: .leading, spacing: 2) {
                    ForEach(rows, id: \.name) { row in
                        let open = periods.openCats.contains(row.name)
                        Button { flip(row.name, \.openCats) } label: {
                            HStack(alignment: .top, spacing: 8) {
                                Arrow(open: open).padding(.top, size.isAccessibilitySize ? 14 : 4)
                                CategoryLine(row: row)
                            }
                            .padding(.vertical, 8)
                            .frame(minHeight: 44)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .expands(open)
                        if open { subcategories(card, row.name).transition(.opacity) }
                    }
                }
                .padding(.vertical, -8)
                if !periods.allCats && card.cats.count > 5 {
                    Button { periods.allCats = true } label: {
                        Text(verbatim: "Усі категорії")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(Theme.textDim)
                            .frame(maxWidth: .infinity, minHeight: 44)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .padding(.top, 8)
                    .padding(.bottom, size.isAccessibilitySize ? 0 : -10)
                }
            }
            .contentShape(Rectangle())
            .gesture(swipe(index))
        }
    }

    private func subcategories(_ card: MonthCard, _ cat: String) -> some View {
        let period = period(card)
        let subs = periods.drill.category(ledger, period, cat).subs
        return VStack(alignment: .leading, spacing: 0) {
            // Одна порожня підкатегорія нічого не розрізняє: одразу операції.
            if subs.count == 1 && subs[0].name.isEmpty {
                BriefList(brief: periods.drill.brief(ledger, period, now: model.now, cat: cat), open: openOp) {
                    showAll(card, cat: cat)
                }
            } else if subs.isEmpty {
                Text(verbatim: "Операцій немає").font(.footnote).foregroundStyle(Theme.textMute)
                    .padding(.vertical, 8)
            } else {
                ForEach(subs, id: \.name) { sub in
                    let key = SubKey(cat: cat, sub: sub.name)
                    let open = periods.openSubs.contains(key)
                    Button { flip(key, \.openSubs) } label: { SubLine(row: sub, open: open) }
                        .buttonStyle(RowPress())
                        .expands(open)
                    if open {
                        BriefList(brief: periods.drill.brief(ledger, period, now: model.now, cat: cat, sub: sub.name),
                                  open: openOp) { showAll(card, cat: cat, sub: sub.name) }
                            .padding(.leading, 22)
                            .transition(.opacity)
                    }
                }
            }
        }
        .padding(.leading, 18)
        .padding(.bottom, 8)
    }

    // MARK: - Мерчанти

    @ViewBuilder private func merchants(_ card: MonthCard) -> some View {
        let period = period(card)
        let rows = periods.drill.merchants(ledger, period)
        if !rows.isEmpty {
            Block(title: "Топ мерчантів", note: card.title.lowercased()) {
                Card(padding: 16) {
                    VStack(alignment: .leading, spacing: 2) {
                        ForEach(rows, id: \.name) { row in
                            let open = periods.openShops.contains(row.name)
                            Button { flip(row.name, \.openShops) } label: { ShopLine(row: row, open: open) }
                                .buttonStyle(.plain)
                                .expands(open)
                            if open {
                                BriefList(brief: periods.drill.brief(ledger, period, now: model.now, merchant: row.name),
                                          open: openOp) { showAll(card, merchant: row.name) }
                                    .padding(.leading, 22)
                                    .padding(.bottom, 8)
                                    .transition(.opacity)
                            }
                        }
                    }
                    .padding(.vertical, -8)
                }
            }
        }
    }
}

/// Де був графік і сторінка в мить вибору місяця.
@MainActor
private final class Pin {
    var chart: CGFloat = 0
    var held: (top: CGFloat, chart: CGFloat)?
}

/// Нижній край видимого в координатах вмісту.
@MainActor
final class Seen {
    var bottom: CGFloat = 0
}

private struct CategoryLine: View {
    let row: CatRow
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            HStack(alignment: size.isAccessibilitySize ? .top : .center, spacing: 10) {
                CatDot(slot: row.slot)
                    // На великому шрифті назва й сума — два рядки: крапка біля першого.
                    .padding(.top, size.isAccessibilitySize ? 18 : 0)
                TitleAmount(stacked: size.isAccessibilitySize) {
                    Text(verbatim: row.name)
                        .font(.subheadline)
                        .foregroundStyle(Theme.text)
                        .lineLimit(size.isAccessibilitySize ? 3 : 1)
                    SumText(row.sum).font(.subheadline.weight(.semibold)).foregroundStyle(Theme.text)
                }
            }
            GeometryReader { space in
                Capsule().fill(Theme.textMute).frame(width: space.size.width * row.width)
            }
            .frame(height: 4)
            .padding(.leading, 18)
            .accessibilityHidden(true)
        }
        .accessibilityElement(children: .combine)
    }
}

/// Витрачене проти минулого місяця: риска — стільки було на цей день.
private struct PaceBar: View {
    let fill: Double
    let mark: Double?

    var body: some View {
        GeometryReader { space in
            ZStack(alignment: .leading) {
                Capsule().fill(Theme.surface3)
                Capsule().fill(Theme.text).frame(width: space.size.width * fill)
            }
            // Риска вища за смугу, тож поверх, а не всередині: інакше смуга росте з нею.
            .overlay(alignment: .leading) {
                if let mark {
                    Theme.textDim
                        .frame(width: 2, height: 18)
                        .offset(x: min(space.size.width - 2, space.size.width * mark))
                }
            }
        }
        .frame(height: 10)
        .accessibilityHidden(true)
    }
}

private struct CapitalChart: View {
    let dots: [Dot]
    let spoken: String
    let from: String
    let to: String

    var body: some View {
        VStack(spacing: 2) {
            GeometryReader { space in
                let width = space.size.width
                let point = { (dot: Dot) in CGPoint(x: 4 + dot.x * (width - 12), y: 74 - dot.y * 58) }
                ZStack(alignment: .topLeading) {
                    Theme.axis.frame(height: 1).offset(y: 80)
                    Path { path in path.addLines(dots.map(point)) }
                        .stroke(Theme.text, style: StrokeStyle(lineWidth: 2, lineJoin: .round))
                    if let last = dots.last {
                        Circle()
                            .fill(Theme.text)
                            .overlay(Circle().stroke(Theme.surface, lineWidth: 2))
                            .frame(width: 9, height: 9)
                            .position(point(last))
                    }
                }
            }
            .frame(height: 82)
            HStack {
                Text(verbatim: from)
                Spacer()
                Text(verbatim: to)
            }
            .font(.caption)
            .foregroundStyle(Theme.textMute)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: spoken))
        .accessibilityAddTraits(.isImage)
    }
}
