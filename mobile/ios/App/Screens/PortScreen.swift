import SwiftUI

/// «Інвестиції»: папери й крипта окремо, як на Mac. Лише перегляд.
struct PortScreen: View {
    let model: AppModel
    let ledger: Ledger
    let periods: Periods
    @Environment(\.shownReach) private var reach

    var body: some View {
        // Тіло читає лише `now` і знімок: око й тема не перераховують портфель.
        let port = ledger.port(now: model.now)
        ScreenScroll {
            ScreenHead(title: "Інвестиції", fresh: ledger.status(now: model.now, reach: reach).port)
            if port.papers != nil, port.coins != nil {
                Segments(items: [false, true], selected: periods.coins, title: { $0 ? "Крипта" : "Цінні папери" }) {
                    periods.coins = $0
                }
                .background(Theme.surface3, in: RoundedRectangle(cornerRadius: 16))
                .padding(.bottom, 14)
            }
            if let whole = port.whole {
                HalfView(model: model, half: whole, label: "Вартість")
            } else if let coins = port.coins, periods.coins || port.papers == nil {
                HalfView(model: model, half: coins, label: "Вартість крипти") { CoinsMoves(model: model, ledger: ledger) }
                below(port)
            } else if let papers = port.papers {
                HalfView(model: model, half: papers, label: "Вартість паперів") {
                    if !port.windows.isEmpty {
                        PortMoves(model: model, ledger: ledger, periods: periods, windows: port.windows)
                    }
                }
                if !port.links.isEmpty { links(port.links) }
                below(port)
            } else {
                NothingCard(text: "Портфель на Mac не підключено")
            }
        }
    }

    private func links(_ links: [PortLink]) -> some View {
        Block(title: "Докладніше") {
            Card {
                Divided(links) { link in
                    Button { model.open(.port(link.page)) } label: {
                        RowLine(title: link.title, sub: link.sub, lines: 2) {
                        } tail: {
                            if let value = link.value { SumText(value) }
                        }
                    }
                    .buttonStyle(RowPress())
                }
            }
        }
    }

    @ViewBuilder private func below(_ port: Port) -> some View {
        Block(title: "Платформи") {
            Card {
                Divided(port.plats) { plat in
                    RowLine(title: plat.name, sub: plat.state, lines: 2) {
                        CatDot(plat.on ? Theme.success : Theme.textMute)
                    } tail: {
                        if let sum = plat.sum {
                            SideColumn { SumText(sum) } note: { Text(verbatim: plat.share) }
                        }
                    }
                }
            }
        }
        if !port.warn.isEmpty {
            Card(padding: 16) {
                Text(verbatim: port.warn.joined(separator: "\n"))
                    .font(.footnote)
                    .foregroundStyle(Theme.warn)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .padding(.top, 14)
        }
    }
}

/// Підсумок, рух і позиції однієї половини.
private struct HalfView<Moves: View>: View {
    let model: AppModel
    let half: Half
    let label: String
    @ViewBuilder var moves: Moves

    init(model: AppModel, half: Half, label: String, @ViewBuilder moves: () -> Moves = { EmptyView() }) {
        (self.model, self.half, self.label, self.moves) = (model, half, label, moves())
    }

    var body: some View {
        SummaryCard(label: label, total: half.total, alt: half.totalAlt) {
            VStack(alignment: .leading, spacing: 2) {
                ForEach(half.facts.indices, id: \.self) { index in
                    SumText(half.facts[index].sum, suffix: half.facts[index].text)
                }
            }
        }
        moves
        ForEach(half.groups, id: \.title) { group in
            VStack(alignment: .leading, spacing: 8) {
                TitleAmount {
                    Text(verbatim: group.title)
                        .font(.headline)
                        .foregroundStyle(Theme.text)
                        .accessibilityAddTraits(.isHeader)
                    if let sum = group.sum {
                        SumText(sum).font(.footnote).foregroundStyle(Theme.textMute)
                    }
                }
                .padding(.horizontal, 2)
                Card { Divided(group.rows) { row in line(row) } }
            }
            .padding(.top, 26)
        }
    }

    @ViewBuilder private func line(_ row: PosRow) -> some View {
        if row.opens {
            Button { model.open(.asset(row.key)) } label: { PositionLine(row: row) }.buttonStyle(RowPress())
        } else {
            PositionLine(row: row)
        }
    }
}

private struct PositionLine: View {
    let row: PosRow
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        TitleAmount(stacked: size.isAccessibilitySize) {
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: row.symbol).font(.subheadline.weight(.semibold)).foregroundStyle(Theme.text)
                Group {
                    if !row.name.isEmpty { Text(verbatim: row.name).lineLimit(size.isAccessibilitySize ? 3 : 1) }
                    PhraseText(row.line)
                }
                .font(.footnote)
                .foregroundStyle(Theme.textMute)
            }
            SideColumn {
                if let sum = row.sum {
                    SumText(sum)
                } else {
                    Text(verbatim: "ціна невідома").foregroundStyle(Theme.textMute)
                }
            } note: {
                if let gain = row.gain { SumText(gain) }
                if let day = row.day { SumText(day, suffix: "за день") }
            }
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(Theme.text)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .frame(maxWidth: .infinity, minHeight: 56, alignment: .leading)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}
