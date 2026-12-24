import SwiftUI

extension EnvironmentValues {
    /// Око ховає суми всюди.
    @Entry var hideSums = false
    /// Стан звʼязку, яким він був до поточного оновлення: інакше рядок угорі
    /// на час запиту міняв би текст і висоту.
    @Entry var shownReach: Reach = .trying
    @Entry var shownNote: String? = nil
    @Entry var rehearsal = Rehearsal()
}

/// З чого почати показ; відмінне від типового лише на знімках у симуляторі.
struct Rehearsal {
    var tab: Tab = .home
    var month = 0
    var scrollEnd = false
    /// Поле «рядок із QR» у симуляторі; на знімках його немає.
    var pasteField = true
    /// «Операції»: набраний пошук, фільтр, відкрита шторка (`op`, `period`, `periodMonths`) і клавіатура.
    var query = ""
    var filter: OpFilter = .all
    var sheet: String? = nil
    var focus = false
    /// Вибраний період і категорія.
    var period: Period? = nil
    var cat: String? = nil
    var sub: String? = nil
    var merchant: String? = nil
    /// «Огляд»: що розгорнуто (`cat`, `sub`, `shop`; у «Боргах» — `debts`) і куди догорнуто (`cats`, `shops`).
    var open: String? = nil
    var at: String? = nil
    var sort: OpSort? = nil
    /// Дотик до місяця графіка: на скільки місяців назад.
    var pick: Int? = nil
    /// «Кошториси»: `projects`, `bills` чи `debts`.
    var part: BillsPart? = nil
    /// «Підписки»: `subs` чи `calendar`, і місяць календаря.
    var pays: PaysPart? = nil
    var payMonth: String? = nil
    /// «Інвестиції»: крипта, вартість замість доходу, вікно; на сторінках — номер вибраного зверху.
    var coins = false
    var value = false
    var window: PortWindow? = nil
    var choice = 0
}

struct SumText: View {
    let sum: Sum
    var suffix: String?
    @Environment(\.hideSums) private var hidden

    init(_ sum: Sum, suffix: String? = nil) {
        self.sum = sum
        self.suffix = suffix
    }

    var body: some View {
        let tail = suffix.map { " " + $0 } ?? ""
        Text(verbatim: (hidden ? sum.hidden : sum.text) + tail)
            .monospacedDigit()
            .lineLimit(suffix == nil ? 1 : nil)
            // До 0.7 суму тримає в рядку `TitleAmount`; нижче — лише вже під назвою
            // чи на своєму рядку, де інакше вона обрізалася б.
            .minimumScaleFactor(0.5)
            .modifier(Toned(tone: sum.tone))
            .accessibilityLabel(Text(verbatim: (sum.covered(hidden) ? hiddenSpoken() : sum.spoken) + tail))
    }
}

extension Sum {
    /// Око ховає лише мої суми. Ціна паперу чи відсоток на екрані лишаються, і голос
    /// мусить їх назвати.
    func covered(_ hidden: Bool) -> Bool { hidden && text != self.hidden }
}

/// Та сама сума в другій валюті, дрібно під головною.
struct AltSum: View {
    let sum: Sum

    var body: some View {
        SumText(sum)
            .font(.footnote)
            .foregroundStyle(Theme.textMute)
    }
}

/// `plain` лишає колір того, хто викликав.
struct Toned: ViewModifier {
    let tone: Tone

    func body(content: Content) -> some View {
        switch tone {
        case .plain: content
        case .good: content.foregroundStyle(Theme.success)
        case .bad: content.foregroundStyle(Theme.danger)
        }
    }
}

struct PhraseText: View {
    let phrase: Phrase
    @Environment(\.hideSums) private var hidden

    init(_ phrase: Phrase) {
        self.phrase = phrase
    }

    var body: some View {
        let shown = hidden ? phrase.hidden : phrase.text
        Text(verbatim: shown)
            .monospacedDigit()
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityLabel(Text(verbatim: Self.spoken(shown)))
    }

    /// Крапки замість суми голосом нічого не кажуть, а мінус VoiceOver пропускає. Знак
    /// валюти стоїть за нерозривним пробілом; «× 71,59 $» після звичайного — вже не сума.
    static func spoken(_ text: String) -> String {
        text.replacing(/••••(\u{00A0}[^\s.,]+)?/, with: hiddenSpoken()).replacing("−", with: "мінус ")
    }
}

struct CatDot: View {
    let color: Color

    init(slot: UInt8) { color = Theme.slot(slot) }
    init(_ color: Color) { self.color = color }

    var body: some View {
        Circle().fill(color).frame(width: 8, height: 8).accessibilityHidden(true)
    }
}

struct Card<Content: View>: View {
    var padding: CGFloat = 0
    var fill: Color = Theme.surface
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 0) { content }
            .padding(padding)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(fill)
            .clipShape(RoundedRectangle(cornerRadius: 18))
            .overlay(RoundedRectangle(cornerRadius: 18).strokeBorder(Theme.border, lineWidth: 1))
    }
}

/// Лінія між рядками картки.
struct Rule: View {
    var body: some View {
        Theme.border.frame(height: 1).accessibilityHidden(true)
    }
}

/// Рядки з лініями між ними.
struct Divided<Item, Row: View>: View {
    let items: [Item]
    @ViewBuilder var row: (Item) -> Row

    init(_ items: [Item], @ViewBuilder row: @escaping (Item) -> Row) {
        self.items = items
        self.row = row
    }

    var body: some View {
        ForEach(items.indices, id: \.self) { index in
            if index > 0 { Rule() }
            row(items[index])
        }
    }
}

struct Block<Content: View>: View {
    let title: String
    var note: String?
    @ViewBuilder var content: Content
    @Environment(\.dynamicTypeSize) private var size

    init(title: String, note: String? = nil, @ViewBuilder content: () -> Content) {
        self.title = title
        self.note = note
        self.content = content()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            // Поруч із приміткою на великому шрифті заголовок рвався б посеред слова.
            TitleAmount(stacked: size.isAccessibilitySize) {
                Text(verbatim: title)
                    .font(.headline)
                    .foregroundStyle(Theme.text)
                    .accessibilityAddTraits(.isHeader)
                if let note {
                    Text(verbatim: note).font(.footnote).monospacedDigit().foregroundStyle(Theme.textMute)
                }
            }
            .padding(.horizontal, 2)
            content
        }
        .padding(.top, 26)
    }
}

/// Рядок списку: ліворуч крапка чи дата, назва з підписом, праворуч сума.
struct RowLine<Lead: View, Tail: View>: View {
    let title: String
    var sub: String?
    var lines = 1
    var ink = Theme.text
    var subInk = Theme.textMute
    @ViewBuilder var lead: Lead
    @ViewBuilder var tail: Tail
    @Environment(\.dynamicTypeSize) private var size
    @ScaledMetric(relativeTo: .subheadline) private var letter: CGFloat = 15

    init(title: String, sub: String? = nil, lines: Int = 1, ink: Color = Theme.text,
         subInk: Color = Theme.textMute,
         @ViewBuilder lead: () -> Lead = { EmptyView() }, @ViewBuilder tail: () -> Tail = { EmptyView() })
    {
        self.ink = ink
        self.subInk = subInk
        self.title = title
        self.sub = sub
        self.lines = lines
        self.lead = lead()
        self.tail = tail()
    }

    var body: some View {
        // Високий рядок: крапка — біля назви, а не посередині між нею й сумою.
        HStack(alignment: size.isAccessibilitySize ? .firstTextBaseline : .center, spacing: 12) {
            lead.alignmentGuide(.firstTextBaseline) { $0[VerticalAlignment.center] + letter * 0.26 }
            TitleAmount(stacked: size.isAccessibilitySize) {
                VStack(alignment: .leading, spacing: 1) {
                    Text(verbatim: title)
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(ink)
                    if let sub {
                        Text(verbatim: sub)
                            .font(.footnote)
                            .monospacedDigit()
                            .foregroundStyle(subInk)
                    }
                }
                .lineLimit(size.isAccessibilitySize ? max(3, lines) : lines)
                tail
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(ink)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .frame(maxWidth: .infinity, minHeight: 56, alignment: .leading)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

/// День і місяць стовпчиком перед назвою.
struct DateColumn: View {
    let day: String
    let mon: String
    var ink = Theme.text

    var body: some View {
        VStack(spacing: 0) {
            Text(verbatim: day).font(.title3.weight(.bold)).monospacedDigit().foregroundStyle(ink)
            Text(verbatim: mon).font(.caption).foregroundStyle(Theme.textMute)
        }
        .lineLimit(1)
        .minimumScaleFactor(0.5)
        .frame(width: 40)
    }
}

/// Платіж: дата стовпчиком. Минулий — тьмяніший, а словами це каже підпис.
struct PayLine: View {
    let row: PayRow
    var lines = 1

    var body: some View {
        let ink = row.past ? Theme.textDim : Theme.text
        RowLine(title: row.title, sub: row.sub, lines: lines, ink: ink) {
            DateColumn(day: row.day, mon: row.mon, ink: ink)
        } tail: {
            if let sum = row.sum {
                SumText(sum)
            } else if row.unknown {
                Text(verbatim: "сума невідома").foregroundStyle(Theme.textMute)
            }
        }
    }
}
