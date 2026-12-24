import SwiftUI

/// Рахунок за проєктом: ті самі поля, що у вікні на Mac.
struct InvoicePage: View {
    let model: AppModel
    let ledger: Ledger
    let key: String
    let periods: Periods

    /// `nil` — ще не відкривали: пояснення «не відкрився» тоді не має блимати.
    @State private var opened: Opened?
    /// Кнопка стоїть там само, де щойно торкнулися «Скласти рахунок»: друге
    /// торкання поспіль виставило б рахунок, якого людина ще не бачила.
    @State private var seen = false

    private struct Opened {
        let form: InvoiceForm?
    }

    var body: some View {
        let desk = model.desk
        // Чернетки живуть у Rust: без цього читання SwiftUI не перемалює після правки.
        _ = desk?.version
        let view = opened?.form?.view()
        let flying = desk?.action == .invoice
        return PageFrame(title: "Рахунок", sub: view.map { "\($0.client) · \($0.project)" }, back: model.closePage) {
            if let view { TotalHead(view: view) }
        } middle: {
            if let desk, let form = opened?.form, let view {
                // Невідомий рахунок стоїть таким, як пішов: правка не потрапила б у повтор.
                fields(desk, form, view).disabled(flying || view.pending != nil)
            } else if opened != nil {
                NothingCard(text: desk == nil ? "Чернетки не відкрилися, тому рахунок звідси не виставити"
                    : desk?.notice?.text.text ?? "Рахунок не відкрився")
            }
        } foot: {
            if let desk, let form = opened?.form, let view {
                foot(desk, form, view, flying: flying)
            }
        }
        // Після нового знімка форму відкривають заново: типові значення вже інші.
        .onChange(of: [ObjectIdentifier(ledger), desk.map(ObjectIdentifier.init)], initial: true) {
            // Повідомлення попереднього екрана тут ні до чого.
            if opened == nil { desk?.dismissNotice() }
            opened = Opened(form: desk?.invoice(ledger, key, now: model.now))
        }
    }

    /// Де ввімкнути дозвіл; `nil` — він є.
    private var lockedNote: String? {
        ledger.projects(filter: .all, drafts: nil).lockedNote
    }

    @ViewBuilder private func fields(_ desk: Desk, _ form: InvoiceForm, _ view: InvoiceFormView) -> some View {
        // Шлях до налаштування довгий: у двох рядках над кнопкою великий шрифт його обрізав.
        if let lockedNote {
            NothingCard(text: lockedNote).padding(.bottom, 14)
        }
        if let question = view.openQuestion {
            Card {
                VStack(alignment: .leading, spacing: 4) {
                    Text(verbatim: question.title)
                        .font(.headline)
                        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
                        .foregroundStyle(Theme.text)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityAddTraits(.isHeader)
                    PhraseText(question.text).font(.footnote).foregroundStyle(Theme.textDim)
                }
                .padding(16)
                Rule()
                ActionLine(title: question.replaceLabel, sub: question.replaceHint, on: view.replace == true) {
                    desk.fill { form.setReplace(replace: true) }
                }
                Rule()
                ActionLine(title: question.keepLabel, sub: question.keepHint, on: view.replace == false) {
                    desk.fill { form.setReplace(replace: false) }
                }
            }
        }
        Block(title: "Рахунок") {
            Card {
                // Номер стоїть одним рядком: на найбільших шрифтах від нього лишалося «INV-2026-0…».
                line(desk, form, "Номер", view.no, .no).dynamicTypeSize(...DynamicTypeSize.accessibility2)
                Rule()
                PickLine(label: "Дата", value: view.date.text, error: view.date.error) {
                    model.presentDay("Дата рахунку", ledger: ledger, iso: view.dateIso) { day in
                        desk.fill { form.setText(field: .date, text: day) }
                    }
                }
                Rule()
                PickLine(label: "Мої реквізити", value: view.profile ?? "Немає", locked: view.profiles.count < 2) {
                    presentChoice("Мої реквізити", view.profiles.map { name in
                        (name, name == view.profile, { desk.fill { form.setProfile(profile: name) } })
                    })
                }
            }
        }
        Block(title: "Клієнт") {
            Card {
                line(desk, form, "Клієнт (юридична назва)", view.cname, .cname)
                Rule()
                line(desk, form, "Reg. No / код", view.creg, .creg)
                Rule()
                line(desk, form, "Адреса клієнта", view.caddr, .caddr)
                Rule()
                line(desk, form, "Договір (необовʼязково)", view.agr, .agr)
                Rule()
                line(desk, form, "Дата договору", view.agrd, .agrd)
            }
        }
        Block(title: "Валюта") {
            Card {
                Divided(view.currencies) { choice in
                    // Курс під євро стоїть і без вибору: інакше вибір зсував би нижнє.
                    let rate = choice.currency == .eur ? view.euroRate : nil
                    ActionLine(title: choice.label, sub: choice.unavailable ?? rate,
                               on: choice.currency == view.currency)
                    {
                        desk.fill { form.setCurrency(currency: choice.currency) }
                    }
                    .disabled(choice.unavailable != nil)
                    .opacity(choice.unavailable == nil ? 1 : 0.55)
                }
            }
        }
        Block(title: "Ціни й формат") {
            Card {
                Divided(view.priceChoices) { choice in
                    ActionLine(title: choice.label, on: choice.prices == view.prices) {
                        desk.fill { form.setPrices(prices: choice.prices) }
                    }
                }
                Rule()
                PickLine(label: "Формат", value: view.formats.first { $0.format == view.format }?.label ?? "") {
                    presentChoice("Формат", view.formats.map { choice in
                        (choice.label, choice.format == view.format, {
                            desk.fill { form.setFormat(format: choice.format) }
                        })
                    })
                }
            }
        }
    }

    private func line(_ desk: Desk, _ form: InvoiceForm, _ label: String, _ field: FieldView,
                      _ id: InvoiceField) -> some View
    {
        FieldLine(label: label, field: field) { text in
            desk.fill { form.setText(field: id, text: text) }
        }
    }

    private func presentChoice(_ title: String, _ items: [(String, Bool, @MainActor () -> Void)]) {
        model.present("choice") { [model] in
            VStack(alignment: .leading, spacing: 0) {
                SheetTitle(title: title)
                Card(fill: Theme.surface2) {
                    ForEach(items.indices, id: \.self) { index in
                        if index > 0 { Rule() }
                        ActionLine(title: items[index].0, on: items[index].1) {
                            items[index].2()
                            model.closeSheet()
                        }
                    }
                }
            }
        }
    }

    private func foot(_ desk: Desk, _ form: InvoiceForm, _ view: InvoiceFormView, flying: Bool) -> some View {
        // Поки летить, команда вже в скриньці «невідомих», а казати про сумнів ще зарано.
        let why = flying ? "Передаю на Mac…"
            : view.unknown ?? (lockedNote == nil ? view.blocked : "Зміни з телефона вимкнені")
        let off = !view.canIssue || desk.action != nil
        return VStack(spacing: 6) {
            NoticeLine(text: desk.notice?.text, good: desk.notice?.good == true,
                       rest: why.map { Phrase(text: $0, hidden: $0) })
            Button {
                let issue = { @MainActor in
                    _ = Task { if await model.issueInvoice(form) { periods.part = .bills } }
                }
                if let pending = view.pending { model.presentRetry(pending, retry: issue) } else { issue() }
            } label: {
                Text(verbatim: flying ? "Виставляю…" : view.pending == nil ? "Виставити рахунок" : "Повторити чи відкинути")
            }
            .buttonStyle(Main())
            .disabled(off)
            .opacity(off ? 0.45 : 1)
            .allowsHitTesting(seen)
            .task {
                try? await Task.sleep(for: .milliseconds(600))
                seen = true
            }
        }
    }
}

/// Закріплена сума: головна — за вибраними цінами, під нею друга.
private struct TotalHead: View {
    let view: InvoiceFormView

    var body: some View {
        let net = view.prices == .net
        Card(padding: 12) {
            if let total = view.total {
                SumText(total).font(.largeTitle.weight(.bold)).foregroundStyle(Theme.text)
            } else {
                Text(verbatim: "—").font(.largeTitle.weight(.bold)).foregroundStyle(Theme.textMute)
            }
            Group {
                if let other = net ? view.withTax : view.net {
                    SumText(other, suffix: net ? "з податком" : "без податку")
                } else {
                    Text(verbatim: " ")
                }
            }
            .font(.footnote)
            .foregroundStyle(Theme.textMute)
        }
        .accessibilityElement(children: .combine)
    }
}

extension AppModel {
    /// Виставити й показати, що вийшло. Відмову й «невідомо» каже `desk.notice`.
    @discardableResult func issueInvoice(_ form: InvoiceForm) async -> Bool {
        guard let desk else { return false }
        guard let sent = await desk.send(.invoice, { _ in try form.prepare() }), sent.kind == .done else { return false }
        presentIssued(sent)
        return true
    }
}
