import SwiftUI

/// Відповіді моста для «Огляду» по одній на копію, валюту (це вже інший `Ledger`)
/// і період: перемальовувань багато, а відбір іде по всій історії.
@MainActor
final class Drill {
    private struct Key: Hashable {
        let cat: String?
        let sub: String?
        let merchant: String?
    }

    private var ledger: Ledger?
    private var period: Period?
    private var more: PeriodMore?
    private var cats: [String: CategoryCard] = [:]
    private var briefs: [Key: Brief] = [:]
    /// Скільки разів справді питали міст.
    private(set) var asked = 0

    private func fit(_ ledger: Ledger, _ period: Period) {
        // Тримаємо сам об'єкт: адресу звільненого міг би отримати новий.
        guard self.ledger !== ledger || self.period != period else { return }
        (self.ledger, self.period, more, cats, briefs) = (ledger, period, nil, [:], [:])
    }

    func summary(_ ledger: Ledger, _ period: Period) -> PeriodMore {
        fit(ledger, period)
        if let more { return more }
        asked += 1
        let new = ledger.periodMore(period: period)
        more = new
        return new
    }

    func merchants(_ ledger: Ledger, _ period: Period) -> [NameRow] {
        summary(ledger, period).merchants
    }

    func category(_ ledger: Ledger, _ period: Period, _ name: String) -> CategoryCard {
        fit(ledger, period)
        if let card = cats[name] { return card }
        asked += 1
        let new = ledger.category(period: period, name: name)
        cats[name] = new
        return new
    }

    func brief(_ ledger: Ledger, _ period: Period, now: Int64, cat: String? = nil, sub: String? = nil,
               merchant: String? = nil) -> Brief
    {
        fit(ledger, period)
        let key = Key(cat: cat, sub: sub, merchant: merchant)
        if let brief = briefs[key] { return brief }
        asked += 1
        let new = ledger.brief(query: OpsQuery(
            filter: .all, query: "", period: period, cat: cat, sub: sub, merchant: merchant, regular: nil, counted: true,
            sort: .date, ascending: false), now: now)
        briefs[key] = new
        return new
    }
}

/// Порожня назва — це «без підкатегорії»; у відбір іде порожня.
func subName(_ name: String) -> String {
    name.isEmpty ? "Без підкатегорії" : name
}

/// Показує, що рядок відкривається.
struct Arrow: View {
    let open: Bool

    var body: some View {
        Image(systemName: "chevron.right")
            .font(.system(size: 12, weight: .bold))
            .rotationEffect(.degrees(open ? 90 : 0))
            .foregroundStyle(Theme.textMute)
            .frame(width: 14)
            .accessibilityHidden(true)
    }
}

extension View {
    /// Рядок, що розгортається: VoiceOver каже стан.
    func expands(_ open: Bool) -> some View {
        accessibilityValue(Text(verbatim: open ? "розгорнуто" : "згорнуто"))
    }
}

/// Підкатегорія: назва, кількість, сума, частка в категорії.
struct SubLine: View {
    let row: SubRow
    let open: Bool
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            Arrow(open: open).padding(.top, size.isAccessibilitySize ? 14 : 4)
            TitleAmount(stacked: size.isAccessibilitySize) {
                Text(verbatim: subName(row.name))
                    .font(.subheadline)
                    .foregroundStyle(Theme.text)
                    .lineLimit(size.isAccessibilitySize ? 3 : 1)
                // На найбільших шрифтах три значення в ряд не вміщаються.
                if size.isAccessibilitySize {
                    Flow(across: 12) { figures }
                } else {
                    HStack(spacing: 8) { figures }
                }
            }
        }
        .padding(.vertical, 12)
        .frame(minHeight: 44)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder private var figures: some View {
        Text(verbatim: "\(row.count)×").font(.footnote).monospacedDigit().foregroundStyle(Theme.textMute)
        SumText(row.sum).font(.subheadline.weight(.semibold)).foregroundStyle(Theme.text)
        Text(verbatim: row.shareText).font(.footnote).monospacedDigit().foregroundStyle(Theme.textMute)
    }
}

struct ShopLine: View {
    let row: NameRow
    let open: Bool
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            Arrow(open: open).padding(.top, size.isAccessibilitySize ? 14 : 4)
            VStack(alignment: .leading, spacing: 7) {
                TitleAmount(stacked: size.isAccessibilitySize) {
                    Text(verbatim: row.name)
                        .font(.subheadline)
                        .foregroundStyle(Theme.text)
                        .lineLimit(size.isAccessibilitySize ? 3 : 1)
                    HStack(spacing: 8) {
                        Text(verbatim: "\(row.count)×").font(.footnote).monospacedDigit()
                            .foregroundStyle(Theme.textMute)
                        SumText(row.sum).font(.subheadline.weight(.semibold)).foregroundStyle(Theme.text)
                    }
                }
                GeometryReader { space in
                    Capsule().fill(Theme.textMute).frame(width: space.size.width * row.ratio)
                }
                .frame(height: 4)
                .accessibilityHidden(true)
            }
        }
        .padding(.vertical, 8)
        .frame(minHeight: 44)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

/// Операції під розгорнутим рядком і «Показати всі N».
struct BriefList: View {
    let brief: Brief
    let open: (OpRow) -> Void
    let all: () -> Void
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(brief.rows, id: \.id) { row in
                Button { open(row) } label: { line(row) }
                    .buttonStyle(RowPress())
            }
            if let more = brief.more {
                Button(action: all) {
                    Text(verbatim: more)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(Theme.textDim)
                        .multilineTextAlignment(.leading)
                        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
        }
    }

    private func line(_ row: OpRow) -> some View {
        TitleAmount(stacked: size.isAccessibilitySize) {
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: row.title).font(.footnote.weight(.medium)).foregroundStyle(Theme.text)
                Text(verbatim: row.sub).font(.caption).monospacedDigit().foregroundStyle(Theme.textMute)
            }
            .lineLimit(size.isAccessibilitySize ? 3 : 1)
            SumText(row.sum).font(.footnote.weight(.semibold)).foregroundStyle(Theme.text)
        }
        .padding(.vertical, 7)
        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}
