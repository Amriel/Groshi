import SwiftUI

/// Вкладка «Порадник»: розмови, готові питання і вхід у нову розмову. Відповідає Mac.
struct AdvisorScreen: View {
    let model: AppModel
    let ledger: Ledger
    @Environment(\.shownReach) private var reach

    var body: some View {
        let view = ledger.advisor(now: model.now)
        VStack(spacing: 0) {
            ScreenScroll {
                ScreenHead(title: "Порадник", fresh: ledger.status(now: model.now, reach: reach).bank)
                if view.allowed {
                    about(view)
                    ChatsList(model: model, view: view)
                } else {
                    AdvisorOff()
                }
            }
            if view.allowed { AskEntry(model: model, ledger: ledger, view: view) }
        }
        .background(Theme.bg)
    }

    /// Хто відповідає, чи бачить він назви, і скільки лишилося в підписці.
    private func about(_ view: AdvisorView) -> some View {
        Flow(across: 12, down: 0) {
            if let pick = model.desk?.pick(ledger, nil) {
                PickButton(text: pick.who) { model.presentPick(ledger, nil) }
            } else {
                PickButton(text: view.who)
            }
            if view.hidden {
                Text(verbatim: "назви приховано").foregroundStyle(Theme.textMute).padding(.vertical, 5)
            }
            ForEach(view.limits.indices, id: \.self) { index in
                let limit = view.limits[index]
                Text(verbatim: limit.text)
                    .monospacedDigit()
                    .foregroundStyle(limit.alarm ? Theme.warn : Theme.textMute)
                    .padding(.vertical, 5)
            }
        }
        .font(.footnote)
        .padding(.bottom, 12)
    }
}

private struct ChatsList: View {
    let model: AppModel
    let view: AdvisorView
    @Environment(\.hideSums) private var hidden

    var body: some View {
        // Нова розмова, якої у знімку ще немає: інакше до неї не було б як повернутися.
        let fresh = model.talk?.answer.flatMap { answer in
            view.chats.contains { $0.id == answer.chat } || answer.question.isEmpty ? nil : answer
        }
        if view.chats.isEmpty, fresh == nil {
            NothingCard(text: "Розмов ще немає. Спитайте своє або виберіть готове питання внизу")
        } else {
            Card {
                if let fresh {
                    row(title(fresh.question), state(fresh), fresh.chat)
                    if !view.chats.isEmpty { Rule() }
                }
                Divided(view.chats) { chat in
                    let answer = model.talk?.answer
                    row(hidden ? chat.title.hidden : chat.title.text,
                        answer?.chat == chat.id ? state(answer!) : chat.live ? "відповідає…" : chat.sub, chat.id)
                }
            }
        }
        if let older = view.older { FootNote(text: older) }
    }

    private func title(_ question: [TextBlock]) -> String {
        question.plain(hidden)
    }

    private func state(_ answer: Talk.Answer) -> String {
        switch answer.end {
        case nil: "відповідає…"
        case .lost: "звʼязок обірвався"
        default: "щойно"
        }
    }

    private func row(_ title: String, _ sub: String, _ chat: String?) -> some View {
        Button { model.open(.chat(chat)) } label: {
            // Збоку від рядка: у `tail` на великому шрифті сама стрілка лягала б окремим рядком.
            HStack(spacing: 0) {
                RowLine(title: title, sub: sub)
                Arrow(open: false).padding(.trailing, 16)
            }
        }
        .buttonStyle(RowPress())
    }
}

/// Mac ще не дозволив питань: що саме ввімкнути й де.
struct AdvisorOff: View {
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        VStack(spacing: 14) {
            Icon(name: "i-advisor", side: 30)
                .foregroundStyle(Theme.textDim)
                .frame(width: 76, height: 76)
                .background(Theme.surface, in: RoundedRectangle(cornerRadius: 22))
                .overlay(RoundedRectangle(cornerRadius: 22).strokeBorder(Theme.border, lineWidth: 1))
                .padding(.bottom, 6)
            Text(verbatim: "Питання з iPhone вимкнено")
                .font(.title3.weight(.bold))
                .foregroundStyle(Theme.text)
                .accessibilityAddTraits(.isHeader)
            Text(verbatim: "Відповідає «Порадник» на вашому Mac. Дозвольте це там один раз:")
                .foregroundStyle(Theme.textDim)
            Card(padding: 16) {
                VStack(spacing: 4) {
                    Text(verbatim: "Налаштування → Телефон →").foregroundStyle(Theme.textDim)
                    Text(verbatim: "Питання Порадникові з телефона").fontWeight(.semibold).foregroundStyle(Theme.text)
                }
                .frame(maxWidth: .infinity)
            }
            .accessibilityElement(children: .combine)
        }
        .font(.subheadline)
        .multilineTextAlignment(.center)
        .fixedSize(horizontal: false, vertical: true)
        .padding(.horizontal, size.isAccessibilitySize ? 0 : 20)
        .padding(.top, 72)
        .frame(maxWidth: .infinity)
    }
}

/// Готові питання й поле внизу вкладки. Саме поле тут — кнопка: вкладки клавіатури не
/// знають, і вона закрила б його; набирають уже на сторінці розмови.
private struct AskEntry: View {
    let model: AppModel
    let ledger: Ledger
    let view: AdvisorView
    @Environment(\.hideSums) private var hidden

    var body: some View {
        let typed = model.desk?.question(nil) ?? ""
        let running = model.talk?.running == true
        VStack(alignment: .leading, spacing: 12) {
            if let why = model.askTrouble(view) { AskNote(text: why) }
            Suggestions(model: model, ledger: ledger, view: view)
            HStack(spacing: 10) {
                Button { model.open(.chat(running ? model.talk?.answer?.chat : nil)) } label: {
                    Text(verbatim: running ? "Відповідає…" : typed.isEmpty ? "Спитати про свої гроші" : typed.covered(hidden))
                        .lineLimit(1)
                        .foregroundStyle(running || typed.isEmpty ? Theme.textMute : Theme.text)
                        .askField()
                }
                .buttonStyle(.plain)
                AskButton(state: running ? .busy : typed.isEmpty ? .off : .ready) { model.ask(ledger, nil) }
            }
        }
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
        .padding(EdgeInsets(top: 10, leading: 16, bottom: 12, trailing: 16))
        .background(Theme.bg)
    }
}

/// Дотик одразу питає, як і на Mac.
struct Suggestions: View {
    let model: AppModel
    let ledger: Ledger
    let view: AdvisorView

    var body: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 6) {
                ForEach(view.suggest.indices, id: \.self) { index in
                    let ready = view.suggest[index]
                    FilterChip(title: ready.title, on: false) { model.ask(ledger, nil, ready.text) }
                        .accessibilityHint(Text(verbatim: "Одразу питає"))
                }
            }
        }
        .scrollIndicators(.hidden)
        .scrollClipDisabled()
        .disabled(model.desk == nil || model.talk?.running != false)
        .opacity(model.talk?.running == true ? 0.5 : 1)
    }
}

struct AskNote: View {
    let text: String

    var body: some View {
        Text(verbatim: text)
            .font(.footnote)
            .foregroundStyle(Theme.warn)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 2)
    }
}

/// Стрілка або «стоп», завжди на тому самому місці.
struct AskButton: View {
    enum Face { case off, ready, stop, busy }

    let state: Face
    let act: () -> Void

    var body: some View {
        Button(action: act) {
            Image(systemName: state == .stop || state == .busy ? "stop.fill" : "arrow.up")
                .font(.system(size: state == .stop || state == .busy ? 15 : 18, weight: .semibold))
                .foregroundStyle(ink)
                .frame(width: 48, height: 48)
                .background(fill, in: RoundedRectangle(cornerRadius: 16))
                .contentShape(Rectangle())
        }
        .buttonStyle(Steady())
        .disabled(state == .off || state == .busy)
        .accessibilityLabel(Text(verbatim: state == .stop || state == .busy ? "Зупинити" : "Спитати"))
    }

    private var ink: Color {
        switch state {
        case .off, .busy: Theme.textMute
        case .ready: Theme.accentContrast
        case .stop: Theme.bg
        }
    }

    private var fill: Color {
        switch state {
        case .off, .busy: Theme.surface3
        case .ready: Theme.accent
        case .stop: Theme.text
        }
    }
}

extension View {
    /// Поле питання: і справжнє, і кнопка на його місці.
    func askField() -> some View {
        padding(.horizontal, 16)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity, minHeight: 48, alignment: .leading)
            .background(Theme.surface, in: RoundedRectangle(cornerRadius: 16))
            .overlay(RoundedRectangle(cornerRadius: 16).strokeBorder(Theme.border, lineWidth: 1))
            .contentShape(Rectangle())
    }
}

extension AppModel {
    /// Чому спитати не вийде або щойно не вийшло.
    func askTrouble(_ view: AdvisorView) -> String? {
        if draftsBroken { return "Чернетки не відкрилися, тож спитати не можна. Стерти їх — на вкладці «Кошториси»" }
        if let notice = desk?.notice, !notice.good { return notice.text.text }
        return view.blocked
    }

    /// `ready` — готове питання: набране в полі воно не чіпає.
    func ask(_ ledger: Ledger, _ chat: String?, _ ready: String? = nil) {
        guard let talk, !talk.running, !talk.sending else { return }
        if page != .chat(chat) { open(.chat(chat)) }
        Task { await talk.send(ledger, chat, ready) }
    }
}

extension [TextBlock] {
    /// Питання одним рядком: воно завжди чистий текст.
    func plain(_ hidden: Bool) -> String {
        compactMap { block in
            guard case .text(let runs) = block else { return nil }
            return runs.map { hidden ? $0.hidden : $0.text }.joined()
        }
        .joined(separator: " ")
        .replacing("\n", with: " ")
    }
}
