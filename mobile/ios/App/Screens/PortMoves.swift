import SwiftUI

/// Рух паперів у вибраному вікні: лінія, плитки й пояснення до них.
struct PortMoves: View {
    let model: AppModel
    let ledger: Ledger
    let periods: Periods
    let windows: [WindowTab]

    var body: some View {
        let of = CurveOf.papers(window: periods.window, profit: periods.profit)
        let moves = ledger.portMoves(now: model.now, window: periods.window)
        Block(title: "Динаміка") {
            VStack(alignment: .leading, spacing: 0) {
                Segments(items: windows.map(\.window), selected: periods.window, title: title, small: true) {
                    periods.window = $0
                }
                .background(Theme.surface3, in: RoundedRectangle(cornerRadius: 16))
                .padding(.bottom, 10)
                Card(padding: 16) {
                    // Над лінією, а не під нею: рядка «купівля, продаж» у «1Д» немає, і
                    // перемикач унизу підстрибував.
                    Segments(items: [true, false], selected: periods.profit,
                             title: { $0 ? "Чистий дохід" : "Вартість" }, small: true) { periods.profit = $0 }
                        .background(Theme.surface2, in: RoundedRectangle(cornerRadius: 16))
                        .padding(.bottom, 14)
                    if let curve = ledger.curve(now: model.now, of: of) {
                        CurveView(ledger: ledger, now: model.now, of: of, curve: curve).padding(.bottom, 14)
                    }
                    if let moves {
                        Tiles(tiles: moves.tiles)
                        PhraseText(moves.note)
                            .font(.footnote)
                            .foregroundStyle(Theme.textMute)
                            .padding(.top, moves.tiles.isEmpty ? 0 : 12)
                    }
                }
            }
            .modifier(KeepsHeight())
        }
    }

    private func title(_ window: PortWindow) -> String {
        windows.first { $0.window == window }?.title ?? ""
    }
}

/// Крипта: історію збирає сам Mac, тож вікон немає.
struct CoinsMoves: View {
    let model: AppModel
    let ledger: Ledger

    var body: some View {
        if let curve = ledger.curve(now: model.now, of: .coins) {
            Block(title: "Динаміка") {
                Card(padding: 16) {
                    CurveView(ledger: ledger, now: model.now, of: .coins, curve: curve)
                }
            }
        }
    }
}

/// Плитки по дві в рядок.
private struct Tiles: View {
    let tiles: [PortTile]

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            ForEach(Array(stride(from: 0, to: tiles.count, by: 2)), id: \.self) { at in
                Columns {
                    ForEach(tiles[at..<min(at + 2, tiles.count)], id: \.title) { tile in
                        VStack(alignment: .leading, spacing: 2) {
                            Text(verbatim: tile.title)
                                .font(.footnote)
                                .foregroundStyle(Theme.textMute)
                                .fixedSize(horizontal: false, vertical: true)
                            SumText(tile.value).font(.headline).foregroundStyle(Theme.text)
                        }
                        .accessibilityElement(children: .combine)
                    }
                }
            }
        }
    }
}
