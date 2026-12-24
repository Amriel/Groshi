import SwiftUI

enum Tab: String, CaseIterable {
    case home, ops, pays, port, bills, advisor

    var title: String {
        switch self {
        case .home: "Огляд"
        case .ops: "Операції"
        case .pays: "Підписки"
        case .port: "Інвестиції"
        case .bills: "Кошториси"
        case .advisor: "Порадник"
        }
    }

    var icon: String {
        switch self {
        case .home: "i-overview"
        case .ops: "i-tx"
        case .pays: "i-subs"
        case .port: "i-inv"
        case .bills: "i-budget"
        case .advisor: "i-advisor"
        }
    }
}

struct Icon: View {
    let name: String
    var side: CGFloat = 22

    var body: some View {
        Image(name).resizable().renderingMode(.template).scaledToFit()
            .frame(width: side, height: side)
            .accessibilityHidden(true)
    }
}

/// Своя панель: системна в iOS 26+ скляна.
struct TabBar: View {
    @Binding var selected: Tab

    var body: some View {
        HStack(spacing: 0) {
            ForEach(Tab.allCases, id: \.self) { tab in
                Button { selected = tab } label: {
                    VStack(spacing: 3) {
                        Icon(name: tab.icon)
                            .foregroundStyle(tab == selected ? Theme.accentInk : Theme.textMute)
                        // Шість підписів не ростуть; збільшений — на утримання.
                        Text(verbatim: tab.title)
                            .font(.system(size: 10, weight: .semibold))
                            .foregroundStyle(tab == selected ? Theme.text : Theme.textMute)
                            .lineLimit(1)
                            .minimumScaleFactor(0.8)
                    }
                    .frame(maxWidth: .infinity, minHeight: 46)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(tab == selected ? .isSelected : [])
                .accessibilityShowsLargeContentViewer {
                    Image(tab.icon).renderingMode(.template)
                    Text(verbatim: tab.title)
                }
            }
        }
        .padding(EdgeInsets(top: 6, leading: 4, bottom: 4, trailing: 4))
        .background { Theme.surface.ignoresSafeArea(edges: .bottom) }
        .overlay(alignment: .top) { Rule() }
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isTabBar)
    }
}
