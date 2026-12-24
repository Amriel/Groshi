import SwiftUI

/// Частини вкладки «Кошториси».
enum BillsPart: String, CaseIterable {
    case projects, bills, debts

    var title: String {
        switch self {
        case .projects: "Проєкти"
        case .bills: "Рахунки"
        case .debts: "Борги"
        }
    }
}

struct BillsScreen: View {
    let model: AppModel
    let ledger: Ledger
    let periods: Periods
    @Binding var tab: Tab
    @Environment(\.shownReach) private var reach

    var body: some View {
        ScreenScroll {
            ScreenHead(title: "Кошториси", fresh: ledger.status(now: model.now, reach: reach).bills)
            Segments(items: BillsPart.allCases, selected: periods.part, title: \.title) { periods.part = $0 }
                .background(Theme.surface3, in: RoundedRectangle(cornerRadius: 16))
                .padding(.bottom, 14)
            switch periods.part {
            case .projects: ProjectsList(model: model, ledger: ledger, periods: periods)
            case .bills: BillsList(model: model, ledger: ledger)
            case .debts: DebtsList(model: model, ledger: ledger, periods: periods, tab: $tab)
            }
        }
    }
}
