import SwiftUI

/// Розмова з Порадником: питання праворуч, відповідь на всю ширину, поле внизу.
struct ChatPage: View {
    let model: AppModel
    let ledger: Ledger
    let chat: String?
    @Environment(\.hideSums) private var hidden
    @FocusState private var typing: Bool
    @State private var place = ScrollPosition()

    var body: some View {
        let advisor = ledger.advisor(now: model.now)
        // Тут, а не в `Lines`: ті перемальовуються з кожним кроком відповіді, а розмова довга.
        let view = chat.flatMap { ledger.chat(id: $0, now: model.now) }
        VStack(spacing: 0) {
            Bar(model: model, ledger: ledger, chat: chat, view: view, advisor: advisor)
            ScrollView {
                Lines(model: model, chat: chat, view: view, advisor: advisor)
                    .padding(EdgeInsets(top: 16, leading: 16, bottom: 20, trailing: 16))
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .scrollIndicators(.hidden)
            .scrollEdgeEffectHidden(true)
            .scrollDismissesKeyboard(.interactively)
            // Коротка розмова — згори, довга відкривається з кінця й росте за текстом, доки
            // людина не відгорнула вгору.
            .defaultScrollAnchor(.top, for: .alignment)
            .defaultScrollAnchor(.bottom, for: .initialOffset)
            .defaultScrollAnchor(.bottom, for: .sizeChanges)
            .scrollPosition($place)
            // Клавіатура ховала б останню відповідь, якщо розмова щойно вміщалася вся.
            .onScrollGeometryChange(for: Sight.self) { Sight($0) } action: { old, new in
                if new.height < old.height, old.atEnd { place.scrollTo(edge: .bottom) }
            }
            if advisor.allowed {
                AskBar(model: model, ledger: ledger, chat: chat, known: view != nil, advisor: advisor, typing: $typing)
                    // Інакше стос ділить висоту навпіл із розмовою, і довге питання на малому
                    // екрані видно по півтора рядка.
                    .layoutPriority(1)
            }
        }
        .background(Theme.bg.ignoresSafeArea())
        .gesture(SideSwipe(yields: true) { right in right } act: { _ in model.closePage() })
        .accessibilityElement(children: .contain)
        .accessibilityAction(.escape, model.closePage)
        .task {
            // Порожня нова розмова відкрита, щоб набирати.
            if chat == nil, model.talk?.running == false, model.talk?.sending == false, model.desk != nil { typing = true }
        }
        // Спитали — далі читають: клавіатура закривала б пів відповіді.
        .onChange(of: model.talk?.running) { _, running in if running == true { typing = false } }
        .onChange(of: view?.live, initial: true) { _, live in
            if let chat, let live, let talk = model.talk { Task { await talk.watch(chat, live) } }
        }
        .onChange(of: model.talk?.answered) { old, new in
            guard old == nil, new != nil else { return }
            AccessibilityNotification.Announcement("Відповідь готова").post()
        }
    }
}

private struct Sight: Equatable {
    let height: CGFloat
    let atEnd: Bool

    init(_ now: ScrollGeometry) {
        height = now.containerSize.height
        atEnd = now.contentOffset.y + height >= now.contentSize.height - 40
    }
}

private struct Bar: View {
    let model: AppModel
    let ledger: Ledger
    let chat: String?
    let view: ChatView?
    let advisor: AdvisorView
    @Environment(\.hideSums) private var hidden

    var body: some View {
        let answer = model.talk?.answer(in: chat, known: view != nil)
        let title = view.map { hidden ? $0.title.hidden : $0.title.text } ?? answer?.question.plain(hidden)
        // Модель у новій розмові стоїть над полем: там її й вибирають.
        let who = model.desk?.pick(ledger, chat)?.way ?? advisor.who
        PageBar(title: title ?? "Нова розмова", sub: view?.sub ?? (advisor.hidden ? "Назви приховано · \(who)" : who), back: model.closePage)
            .overlay(alignment: .bottom) { Rule() }
    }
}

private struct Lines: View {
    let model: AppModel
    let chat: String?
    let view: ChatView?
    let advisor: AdvisorView

    var body: some View {
        let answer = model.talk?.answer(in: chat, known: view != nil)
        let lines = answer?.lines(view) ?? view?.msgs.map(ChatLine.init) ?? []
        if !advisor.allowed {
            AdvisorOff()
        } else if lines.isEmpty, chat != nil {
            NothingCard(text: "Цієї розмови в останніх даних немає")
        } else {
            VStack(alignment: .leading, spacing: 20) {
                // За місцем: коли відповідь приходить у знімку, рядок лишається тим самим.
                ForEach(lines.indices, id: \.self) { index in
                    if lines[index].mine {
                        Question(blocks: lines[index].body)
                    } else {
                        let current = answer.flatMap { index == lines.count - 1 && !$0.gone(view) ? $0 : nil }
                        reply(lines[index], current)
                    }
                }
            }
        }
    }

    private func reply(_ line: ChatLine, _ current: Talk.Answer?) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            if !line.body.isEmpty { AnswerText(blocks: line.body) }
            if let current {
                Doing(model: model, answer: current, who: current.who ?? view?.sub ?? advisor.who)
            } else {
                if let error = line.error { PhraseText(error).font(.subheadline).foregroundStyle(Theme.danger) }
                if let note = line.note { PhraseText(note).font(.footnote).foregroundStyle(Theme.textMute) }
            }
        }
    }
}

private struct Question: View {
    let blocks: [TextBlock]
    @Environment(\.hideSums) private var hidden

    var body: some View {
        HStack(spacing: 0) {
            Spacer(minLength: 44)
            VStack(alignment: .leading, spacing: 8) {
                ForEach(blocks.indices, id: \.self) { index in
                    if case .text(let runs) = blocks[index] {
                        Text(runs.styled(hidden, .body))
                            .foregroundStyle(Theme.text)
                            .accessibilityLabel(Text(verbatim: "Питання: \(runs.voiced(hidden))"))
                    }
                }
            }
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 16)
            .padding(.vertical, 11)
            .background(Theme.surface3, in: UnevenRoundedRectangle(
                topLeadingRadius: 20, bottomLeadingRadius: 20, bottomTrailingRadius: 6, topTrailingRadius: 20))
        }
    }
}

/// Рядок під відповіддю, якої у знімку ще немає. Один на всі стани: зникаючи, він
/// підсмикував би текст.
private struct Doing: View {
    let model: AppModel
    let answer: Talk.Answer
    let who: String

    var body: some View {
        switch answer.end {
        case .failed(let why): said(why, Theme.danger)
        case .lost(let why):
            VStack(alignment: .leading, spacing: 12) {
                said("Звʼязок із Mac обірвався: \(why). Питання не загубилося", Theme.warn)
                Button { Task { await model.talk?.resume() } } label: { Text(verbatim: "Перевірити ще раз") }
                    .buttonStyle(Quiet())
            }
        case .stopped: said("зупинено", Theme.textMute)
        case .done: said(who, Theme.textMute)
        default:
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                CatDot(Theme.textMute).alignmentGuide(.firstTextBaseline) { $0[.bottom] }
                said(now, Theme.textMute)
            }
        }
    }

    private var now: String {
        if model.talk?.stopping == true { return "зупиняю…" }
        if let looks = answer.looks { return "дивлюсь: \(looks)" }
        if !answer.body.isEmpty { return "пише…" }
        return answer.chat == nil ? "передаю на Mac…" : "думає…"
    }

    private func said(_ text: String, _ ink: Color) -> some View {
        PhraseText(Phrase(text: text, hidden: text.covered(true)))
            .font(.footnote)
            .foregroundStyle(ink)
    }
}

private struct AskBar: View {
    let model: AppModel
    let ledger: Ledger
    let chat: String?
    let known: Bool
    let advisor: AdvisorView
    let typing: FocusState<Bool>.Binding
    @Environment(\.hideSums) private var hidden

    var body: some View {
        let text = model.desk?.question(chat) ?? ""
        let running = model.talk?.running == true
        let here = model.talk?.answer(in: chat, known: known) != nil
        VStack(alignment: .leading, spacing: 12) {
            if let why = model.askTrouble(advisor) { AskNote(text: why) }
            if chat == nil, !running, !here { Suggestions(model: model, ledger: ledger, view: advisor) }
            if let pick = model.desk?.pick(ledger, chat) {
                PickButton(text: pick.line) {
                    // Клавіатура закривала б пів шторки.
                    typing.wrappedValue = false
                    model.presentPick(ledger, chat)
                }
            }
            HStack(alignment: .bottom, spacing: 10) {
                field(text, running)
                AskButton(state: running ? here && model.talk?.stopping == false ? .stop : .busy
                    : text.isEmpty || model.desk == nil ? .off : .ready)
                {
                    if running { Task { await model.talk?.stop() } } else { model.ask(ledger, chat) }
                }
            }
        }
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
        .padding(EdgeInsets(top: 10, leading: 16, bottom: 10, trailing: 16))
        .background(Theme.bg.ignoresSafeArea(edges: .bottom))
    }

    private func field(_ text: String, _ running: Bool) -> some View {
        // Під «оком» набране видно, лише доки курсор у полі: правити наосліп не можна.
        let covered = hidden && !typing.wrappedValue && !text.isEmpty
        return TextField("", text: Binding(get: { text }, set: {
            // Клавіатура — окреме вікно, і `TouchWatch` її дотиків не бачить.
            model.touched()
            model.desk?.setQuestion(chat, $0)
        }),
                         prompt: Text(verbatim: running ? "Відповідає…" : chat == nil ? "Спитати про свої гроші"
                             : "Спитати ще").foregroundStyle(Theme.textMute),
                         axis: .vertical)
            .lineLimit(1...6)
            .focused(typing)
            .foregroundStyle(covered ? .clear : Theme.text)
            .overlay(alignment: .topLeading) {
                if covered {
                    Text(verbatim: text.covered(true)).lineLimit(6).foregroundStyle(Theme.text).allowsHitTesting(false)
                }
            }
            .accessibilityLabel(Text(verbatim: "Питання"))
            .accessibilityValue(Text(verbatim: covered ? text.covered(true).voiced : text))
            .askField()
            .onTapGesture { typing.wrappedValue = true }
            .disabled(model.desk == nil)
    }
}

private extension Talk.Answer {
    /// Знімок уже має все сам: останній рядок — його, а не цієї відповіді.
    func gone(_ chat: ChatView?) -> Bool { question.isEmpty && chat?.live != id }
}
