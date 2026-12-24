import SwiftUI

/// Відкрита апка. Усе похідне від даних живе тут і нижче: замикання міняє
/// стан, і разом із цим виглядом воно зникає.
struct OpenScreen: View {
    let model: AppModel
    @Environment(\.rehearsal) private var rehearsal
    @Environment(\.accessibilityReduceMotion) private var still
    @State private var pager = Pager(.home)
    @State private var reach: Reach = .trying
    @State private var note: String?
    @State private var periods = Periods()

    var body: some View {
        ZStack {
            tabs
                // Інакше панель вкладок виїжджала б над клавіатурою й забирала пів списку.
                .ignoresSafeArea(.keyboard)
                .accessibilityHidden(model.page != nil)
            if let page = model.page, let ledger = model.ledger {
                // Клавіатура сторінку піднімає: поле внизу кошторису інакше лишилося б під нею.
                over(page, ledger)
                    // Самого `accessibilityHidden` унизу мало: VoiceOver далі читав вкладки.
                    .accessibilityAddTraits(.isModal)
                    .transition(.move(edge: .trailing))
                    .zIndex(1)
            }
        }
        .animation(still ? nil : .snappy(duration: 0.24), value: model.page == nil)
        .background(Theme.bg.ignoresSafeArea())
        .environment(\.shownReach, reach)
        .environment(\.shownNote, note)
        .onChange(of: model.busy, initial: true) { settle() }
        .onChange(of: model.note) { settle() }
        .onChange(of: still, initial: true) { pager.still = still }
        .onChange(of: advising, initial: true) { model.reading = advising }
        // Лише знімки симулятора: у телефоні все це порожнє.
        .onAppear {
            if rehearsal.tab != pager.tab { pager.pick(rehearsal.tab) }
            if let period = rehearsal.period { (periods.home, periods.ops) = (period, period) }
            if let sort = rehearsal.sort { periods.choose(sort) }
            if let part = rehearsal.part { periods.part = part }
            if let pays = rehearsal.pays { periods.pays = pays }
            if let month = rehearsal.payMonth { periods.payMonth = month }
            periods.coins = rehearsal.coins
            periods.profit = !rehearsal.value
            if let window = rehearsal.window { periods.window = window }
            if rehearsal.cat != nil || rehearsal.merchant != nil {
                periods.show(period: periods.ops, cat: rehearsal.cat, sub: rehearsal.sub, merchant: rehearsal.merchant)
            }
        }
        .task {
            // Вік даних і «сьогодні» — раз на хвилину.
            while !Task.isCancelled {
                model.tick()
                try? await Task.sleep(for: .seconds(60))
            }
        }
    }

    /// Порадник на екрані: сам чи розмовою поверх будь-якої вкладки.
    private var advising: Bool {
        if case .chat = model.page { return true }
        return model.page == nil && pager.tab == .advisor && model.ledger != nil
    }

    @ViewBuilder private func over(_ page: Page, _ ledger: Ledger) -> some View {
        switch page {
        case .estimate(let key): EstimatePage(model: model, ledger: ledger, key: key)
        case .invoice(let key): InvoicePage(model: model, ledger: ledger, key: key, periods: periods)
        case .asset(let key): AssetPage(model: model, ledger: ledger, key: key)
        case .port(.divs): DivsPage(model: model, ledger: ledger)
        case .port(.split): SplitPage(model: model, ledger: ledger)
        case .port(.goal): GoalPage(model: model, ledger: ledger)
        case .port(.taxes): TaxesPage(model: model, ledger: ledger)
        case .port(.watch): WatchPage(model: model, ledger: ledger)
        case .fop: FopPage(model: model, ledger: ledger)
        case .chat(let chat): ChatPage(model: model, ledger: ledger, chat: chat)
        }
    }

    private var tabs: some View {
        let tab = Binding(get: { pager.tab }, set: { pager.pick($0) })
        return VStack(spacing: 0) {
            if let ledger = model.ledger {
                ZStack {
                    // За вкладкою, а не за місцем: сусідня після руху лишається тією самою,
                    // і екран не малюється вдруге.
                    ForEach([pager.tab, pager.aside].compactMap(\.self), id: \.self) { shown in
                        screen(shown, ledger, tab)
                            .modifier(Paged(pager: pager, tab: shown))
                            .accessibilityHidden(shown != pager.tab)
                    }
                }
                .clipped()
                .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { pager.width = $0 }
                .gesture(PageSwipe(pager: pager))
                TabBar(selected: Binding(get: { pager.lit }, set: { pager.pick($0) }))
            } else {
                EmptyScreen(model: model)
            }
        }
    }

    @ViewBuilder private func screen(_ shown: Tab, _ ledger: Ledger, _ tab: Binding<Tab>) -> some View {
        switch shown {
        case .home: HomeScreen(model: model, ledger: ledger, periods: periods, tab: tab)
        case .ops: OpsScreen(model: model, ledger: ledger, periods: periods, tab: tab)
        case .pays: PaysScreen(model: model, ledger: ledger, periods: periods, tab: tab)
        case .port: PortScreen(model: model, ledger: ledger, periods: periods)
        case .bills: BillsScreen(model: model, ledger: ledger, periods: periods, tab: tab)
        case .advisor: AdvisorScreen(model: model, ledger: ledger)
        }
    }

    private func settle() {
        guard !model.busy else { return }
        reach = model.reach
        note = model.note
    }
}
