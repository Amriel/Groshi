import SwiftUI

/// Одна позиція: ціна, моє, показники, думка й журнал брокера.
struct AssetPage: View {
    let model: AppModel
    let ledger: Ledger
    let key: String
    @State private var span = PriceSpan.year
    @Environment(\.rehearsal) private var rehearsal

    var body: some View {
        let asset = ledger.asset(now: model.now, key: key)
        PageFrame(title: asset?.symbol ?? "Позиція", sub: asset?.name, back: model.closePage) {
        } middle: {
            if let asset {
                price(asset)
                lines("Моє", asset.mine)
                lines("Показники", asset.facts)
                if let thesis = asset.thesis {
                    Block(title: "Думка") {
                        Card(padding: 16) {
                            Text(verbatim: thesis)
                                .font(.subheadline)
                                .foregroundStyle(Theme.text)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                }
                Block(title: "Угоди й виплати") {
                    if asset.deals.isEmpty {
                        NothingCard(text: "У звіті брокера їх немає")
                    } else {
                        Card { Divided(asset.deals) { DealLine(deal: $0) } }
                    }
                }
            } else {
                NothingCard(text: "Цієї позиції в портфелі вже немає")
            }
        } foot: {
        }
        .onAppear {
            let spans = asset?.spans.map(\.span) ?? []
            if spans.indices.contains(rehearsal.choice), rehearsal.choice > 0 { span = spans[rehearsal.choice] }
        }
    }

    @ViewBuilder private func price(_ asset: Asset) -> some View {
        let shown = asset.spans.first { $0.span == span } ?? asset.spans.last
        if let price = asset.price {
            Card(padding: 16) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: "Ціна").font(.footnote).foregroundStyle(Theme.textMute)
                    SumText(price).font(.largeTitle.weight(.bold)).foregroundStyle(Theme.text)
                    if let shown {
                        SumText(shown.change, suffix: shown.over).font(.footnote).foregroundStyle(Theme.textMute)
                    }
                }
                .accessibilityElement(children: .combine)
                if let shown { chart(asset, shown.span) }
            }
        }
    }

    @ViewBuilder private func chart(_ asset: Asset, _ span: PriceSpan) -> some View {
        let of = CurveOf.price(key: key, span: span)
        Segments(items: asset.spans.map(\.span), selected: span,
                 title: { span in asset.spans.first { $0.span == span }?.title ?? "" }, small: true)
        {
            self.span = $0
        }
        .background(Theme.surface2, in: RoundedRectangle(cornerRadius: 16))
        .padding(.vertical, 14)
        if let curve = ledger.curve(now: model.now, of: of) {
            CurveView(ledger: ledger, now: model.now, of: of, curve: curve)
        }
        if let average = asset.average {
            Text(verbatim: average.prefix(1).uppercased() + average.dropFirst())
                .font(.caption)
                .monospacedDigit()
                .foregroundStyle(Theme.textMute)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, 6)
        }
    }

    @ViewBuilder private func lines(_ title: String, _ rows: [CardRow]) -> some View {
        if !rows.isEmpty {
            Block(title: title) { Card { Divided(rows) { CardLine(row: $0) } } }
        }
    }
}

private struct DealLine: View {
    let deal: DealRow
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        TitleAmount(stacked: size.isAccessibilitySize) {
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: deal.title).font(.subheadline.weight(.medium)).foregroundStyle(Theme.text)
                Group {
                    PhraseText(deal.line)
                    if !deal.note.text.isEmpty { PhraseText(deal.note) }
                }
                .font(.footnote)
                .foregroundStyle(Theme.textMute)
            }
            SideColumn {
                if let sum = deal.sum { SumText(sum) }
            } note: {
                if let result = deal.result { SumText(result, suffix: "результат") }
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
