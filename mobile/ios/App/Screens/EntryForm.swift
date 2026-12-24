import SwiftUI
import UIKit

// Одна шторка на всі зміни з полями: нова підписка, категорія операції, борг, готівка. Які
// поля показати, що в них не так і чи можна надсилати, каже міст.

extension AppModel {
    /// `back` — куди ведуть «Назад» і «Готово» від Mac; без нього це нове, і повертатися нікуди.
    func presentEntry(_ kind: FormKind, back: (@MainActor () -> Void)? = nil) {
        // Відповідь про попередню зміну тут була б про чуже.
        desk?.dismissNotice()
        showEntry(kind, back)
    }

    /// Те саме після календаря: сказане Mac лишається.
    fileprivate func showEntry(_ kind: FormKind, _ back: (@MainActor () -> Void)?) {
        presentForm(kind.sheet) { [unowned self] in
            EntryForm(model: self, kind: kind, back: back)
        } foot: { [unowned self] in
            EntryFoot(model: self, kind: kind, back: back)
        }
    }

    /// Після нового: що вийшло й «Скасувати», бо картки, куди повернутися, ще немає.
    func presentDone(_ title: Phrase) {
        present("done") { [unowned self] in DoneSheet(model: self, title: title) }
    }
}

private extension FormKind {
    var sheet: String { "entry-\(self)" }

    /// Самі лише категорії: тут вони й є вмістом, тож видно всі.
    var spread: Bool { if case .opCategory = self { true } else { false } }
}

private struct EntryForm: View {
    let model: AppModel
    let kind: FormKind
    let back: (@MainActor () -> Void)?
    @Environment(\.hideSums) private var hidden

    var body: some View {
        if let ledger = model.ledger, let desk = model.desk, let view = desk.entry(ledger, kind, now: model.now) {
            VStack(alignment: .leading, spacing: 0) {
                HStack(alignment: .top, spacing: 12) {
                    SheetTitle(title: view.title, sub: view.sub.map { hidden ? $0.hidden : $0.text })
                        .frame(maxWidth: .infinity, alignment: .leading)
                    // Набране чекає в чернетці, навіть коли шторку закрили: має бути й як його прибрати.
                    Button { desk.edit { $0.dropForm(ledger: ledger, kind: kind) } } label: {
                        Text(verbatim: "Очистити")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(Theme.accentInk)
                            .frame(minHeight: 44)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .dynamicTypeSize(...DynamicTypeSize.accessibility1)
                    .padding(.top, -8)
                    .opacity(view.typed ? 1 : 0)
                    .disabled(!view.typed)
                    .accessibilityHidden(!view.typed)
                }
                Card(fill: Theme.surface2) {
                    ForEach(view.fields, id: \.id) { field in
                        if field.id != view.fields.first?.id { Rule() }
                        row(field, desk, ledger)
                    }
                }
            }
            // Поки зміна летить, набране вже не потрапило б у неї.
            .allowsHitTesting(desk.action == nil)
        } else {
            VStack(alignment: .leading, spacing: 0) {
                SheetTitle(title: "Уже немає чого міняти", sub: "На Mac цього запису не стало або зміни з телефона вимкнули.")
            }
        }
    }

    @ViewBuilder private func row(_ field: FormField, _ desk: Desk, _ ledger: Ledger) -> some View {
        let set = { (text: String) in
            _ = desk.edit { $0.setForm(ledger: ledger, kind: kind, id: field.id, text: text, now: model.now) }
        }
        switch field.input {
        case .text:
            FieldLine(label: field.label, field: field.field, set: set)
        case .lines:
            FieldLine(label: field.label, field: field.field, kind: .lines, set: set)
        case .money(let unit):
            FieldLine(label: field.label, field: field.field, kind: .money, unit: unit, set: set)
        case .day(let iso, let coming):
            PickLine(label: field.label, value: field.field.text.isEmpty ? "Вибрати" : field.field.text,
                     error: field.field.error, locked: field.field.locked)
            {
                pickDay(field.label, iso, coming, ledger, set)
            }
        case .suggest(let options):
            FieldLine(label: field.label, field: field.field, set: set)
            if !field.field.locked, !options.isEmpty {
                if kind.spread {
                    Flow(across: 6, down: 6) { chips(options, set) }
                        .padding(EdgeInsets(top: 2, leading: 16, bottom: 14, trailing: 16))
                        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
                } else {
                    slide(options, set)
                }
            }
        case .choice(let options):
            Text(verbatim: field.label)
                .font(.footnote)
                .foregroundStyle(Theme.textMute)
                .padding(EdgeInsets(top: 11, leading: 16, bottom: 6, trailing: 16))
            slide(options, set)
        case .segments(let options):
            Segments(items: options.map(\.id), selected: options.first { $0.on }?.id ?? "",
                     title: { id in options.first { $0.id == id }?.name ?? id }, pick: set)
        }
    }

    private func chips(_ options: [FormOption], _ set: @escaping (String) -> Void) -> some View {
        ForEach(options, id: \.id) { option in
            FilterChip(title: option.name, on: option.on, slot: option.slot) { set(option.id) }
        }
    }

    /// Ряд до країв картки: обрізаний на полі чип здавався б зламаним.
    private func slide(_ options: [FormOption], _ set: @escaping (String) -> Void) -> some View {
        ScrollViewReader { proxy in
            ScrollView(.horizontal) {
                HStack(spacing: 6) { chips(options, set) }.padding(.horizontal, 16)
            }
            .scrollIndicators(.hidden)
            .onAppear { if let on = options.first(where: \.on) { proxy.scrollTo(on.id, anchor: .center) } }
        }
        .padding(.bottom, 12)
    }

    private func pickDay(_ title: String, _ iso: String?, _ coming: Bool, _ ledger: Ledger,
                         _ set: @escaping (String) -> Void)
    {
        let model = model, kind = kind, back = back
        model.presentDay(title, ledger: ledger, iso: iso, coming: coming, past: !coming,
                         back: { model.showEntry(kind, back) })
        { day in
            set(day)
            model.showEntry(kind, back)
        }
    }
}

private struct EntryFoot: View {
    let model: AppModel
    let kind: FormKind
    let back: (@MainActor () -> Void)?
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        // На великому шрифті дві кнопки поряд рвали б слова.
        let pair = size.isAccessibilitySize ? AnyLayout(VStackLayout(spacing: 10)) : AnyLayout(HStackLayout(spacing: 10))
        if let ledger = model.ledger, let desk = model.desk, let view = desk.entry(ledger, kind, now: model.now) {
            let off = !view.ready || desk.action != nil
            VStack(spacing: 6) {
                NoticeLine(text: desk.notice?.text, good: desk.notice?.good ?? false, rest: view.hint)
                pair {
                    leave
                    Button { send(desk, ledger) } label: {
                        // Mac уже відповів, а новий знімок ще їде: «Надсилаю» поряд із «Додано» збивало б.
                        Text(verbatim: desk.action != .entry(kind) ? view.send
                            : desk.notice == nil ? "Надсилаю…" : "Оновлюю…")
                    }
                    .buttonStyle(Main())
                    .disabled(off)
                    .opacity(off ? 0.4 : 1)
                }
            }
            .dynamicTypeSize(...DynamicTypeSize.accessibility2)
        } else {
            leave.dynamicTypeSize(...DynamicTypeSize.accessibility2)
        }
    }

    private var leave: some View {
        Button {
            model.desk?.dismissNotice()
            back?() ?? model.closeSheet()
        } label: { Text(verbatim: back == nil ? "Закрити" : "Назад") }
            .buttonStyle(Quiet())
    }

    private func send(_ desk: Desk, _ ledger: Ledger) {
        // Клавіатура затулила б відповідь Mac.
        UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
        let model = model, kind = kind, back = back
        Task {
            let sent = await desk.submit(ledger, kind, now: model.now)
            // Шторку вже закрили: друга з нізвідки лякала б.
            guard let sent, sent.kind == .done, model.sheet?.id == kind.sheet else { return }
            // Дійшла попередня спроба, а набране після неї чекає: «Додано» видало б за записане його.
            guard !desk.waits(model.ledger ?? ledger, kind, now: model.now) else { return }
            back?() ?? model.presentDone(sent.message)
        }
    }
}

/// Нове записано: чи воно те, видно з назви, і тут же його можна забрати назад.
private struct DoneSheet: View {
    let model: AppModel
    let title: Phrase
    @Environment(\.hideSums) private var hidden

    var body: some View {
        let desk = model.desk
        let back = desk?.last == .undo && desk?.notice?.good == true
        let undo = model.ledger.flatMap { desk?.undo($0) }
        let off = desk?.action != nil || undo == nil || undo?.blocked != nil || back
        VStack(alignment: .leading, spacing: 10) {
            SheetTitle(title: hidden ? title.hidden : title.text).padding(.bottom, -10)
            // Заголовок уже сказав, що записано; тут — що саме й відповідь на «Скасувати».
            NoticeLine(text: desk?.last == .undo ? desk?.notice?.text : nil, good: back,
                       rest: undo.map { Phrase(text: $0.title, hidden: $0.title) })
            Button { desk.map { model.takeBack($0) } } label: {
                Text(verbatim: back ? "Скасовано" : desk?.action == .undo ? "Скасовую…" : "Скасувати")
            }
            .buttonStyle(Quiet())
            .disabled(off)
            .opacity(off && desk?.action == nil ? 0.4 : 1)
            Button { model.closeSheet() } label: { Text(verbatim: "Готово") }.buttonStyle(Main())
        }
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
    }
}

/// Відповідь Mac у картці й «Скасувати» щойно зробленого. Висота стала: кнопка зʼявляється вже
/// після дотику, і решта картки не має зсунутися під пальцем.
struct AnswerRow: View {
    let desk: Desk
    /// Чи є що скасувати саме тут.
    let undo: Bool
    /// Заголовок того, що нижче: місце під відповідь тримається завжди, і без нього тут
    /// зяяла б порожнеча.
    var idle = ""
    let takeBack: () -> Void

    var body: some View {
        HStack(spacing: 10) {
            NoticeLine(text: desk.notice?.text, good: desk.notice?.good ?? false)
                .overlay(alignment: .bottomLeading) {
                    if desk.notice == nil, !idle.isEmpty {
                        Text(verbatim: idle)
                            .font(.footnote)
                            .foregroundStyle(Theme.textMute)
                            .padding(.leading, 2)
                            .accessibilityAddTraits(.isHeader)
                    }
                }
            if undo {
                Button(action: takeBack) {
                    Text(verbatim: "Скасувати")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(Theme.text)
                        .padding(.horizontal, 14)
                        .frame(minHeight: 44)
                        .background(Theme.surface3, in: Capsule())
                        .contentShape(Capsule())
                }
                .buttonStyle(Steady())
                .fixedSize()
            }
        }
        .frame(minHeight: 44)
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
    }
}

extension AppModel {
    /// Забрати назад щойно зроблене: питати ще раз нема про що, усе перед очима.
    func takeBack(_ desk: Desk) {
        guard let ledger else { return }
        Task { await desk.send(.undo) { try $0.prepareUndo(ledger: ledger) } }
    }
}
