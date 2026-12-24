import SwiftUI

/// Рядок «Огляду», що веде на сторінку податків.
struct FopBlock: View {
    let model: AppModel
    let fop: FopCard

    var body: some View {
        Block(title: "Податки ФОП") {
            Card {
                Button { model.open(.fop) } label: {
                    RowLine(title: "Орієнтовно за \(fop.year) рік", sub: fop.about, lines: 2) {
                    } tail: {
                        SumText(fop.total)
                    }
                }
                .buttonStyle(RowPress())
            }
        }
    }
}

struct FopPage: View {
    let model: AppModel
    let ledger: Ledger

    var body: some View {
        let fop = ledger.fop(now: model.now)
        PageFrame(title: "Податки ФОП", back: model.closePage) {
        } middle: {
            if let fop {
                SummaryCard(label: "Орієнтовно до сплати за \(fop.year) рік", total: fop.total, alt: fop.totalAlt) {}
                Card { Divided(fop.rows) { TaxLine(row: $0) } }.padding(.top, 14)
                Block(title: "Квартали") {
                    if fop.quarters.isEmpty {
                        NothingCard(text: "Зарахувань ще не було")
                    } else {
                        Card { Divided(fop.quarters) { QuarterLine(row: $0) } }
                    }
                }
                Block(title: "Строки") {
                    Card {
                        Divided(fop.terms) { term in
                            RowLine(title: term.title, sub: term.sub, lines: 2,
                                    ink: term.past ? Theme.textDim : Theme.text) {
                            } tail: {
                                Text(verbatim: term.date).monospacedDigit()
                            }
                        }
                    }
                }
                FootNote(text: fop.note)
            } else {
                // Після оновлення даних картки може вже не бути.
                NothingCard(text: "На Mac рахунок ФОП не вибрано")
            }
        } foot: {
        }
    }
}

private struct QuarterLine: View {
    let row: FopRow
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        TitleAmount(stacked: size.isAccessibilitySize) {
            Text(verbatim: row.name).font(.subheadline.weight(.medium)).foregroundStyle(Theme.text)
            SideColumn { SumText(row.income) } note: { PhraseText(row.taxes) }
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(Theme.text)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .frame(maxWidth: .infinity, minHeight: 56, alignment: .leading)
        .accessibilityElement(children: .combine)
    }
}
