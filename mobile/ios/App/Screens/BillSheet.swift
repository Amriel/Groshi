import SwiftUI

extension AppModel {
    /// Картка рахунку. Лише номер: стан щоразу з найсвіжішого знімка, інакше після
    /// оплати картка показувала б старий.
    func presentBill(_ no: String) {
        if case .failed = sharing { sharing = .idle }
        present(BillSheet.id(no)) { [unowned self] in BillSheet(model: self, no: no) }
    }

    /// Після «виставлено». Файл тримає лише замикання цієї шторки.
    func presentIssued(_ sent: Sent) {
        if case .failed = sharing { sharing = .idle }
        // Сторінка, що лишилась би під шторкою, після змаху питала б уже про ще один.
        closePage()
        let (number, total, file) = (sent.number ?? "", sent.total, sent.file)
        // «Виставлено» вже каже заголовок; лишається те, чого він не каже.
        let note = sent.message.text == "Рахунок виставлено" ? nil : sent.message
        present("issued") { [unowned self] in
            IssuedSheet(model: self, number: number, total: total, note: note, file: file)
        }
    }
}

private struct BillSheet: View {
    let model: AppModel
    let no: String
    /// Шторка виростає під пальцем, що щойно відкрив її в списку: друге торкання поспіль
    /// позначило б оплату, про яку ніхто не думав.
    @State private var seen = false

    /// З номером: файл попереднього рахунку не має виринути над карткою іншого.
    static func id(_ no: String) -> String { "bill-\(no)" }

    var body: some View {
        let ledger = model.ledger
        let bills = ledger?.bills(now: model.now)
        let row = bills.flatMap { ($0.open + $0.paid).first { $0.no == no } }
        VStack(alignment: .leading, spacing: 0) {
            SheetTitle(title: invoiceTitle(no), sub: row?.client)
            if let ledger, let row, let state = ledger.invoiceState(no: no) {
                Card(padding: 16, fill: Theme.surface2) {
                    SumText(row.sum).font(.largeTitle.weight(.bold)).foregroundStyle(Theme.text)
                    Text(verbatim: row.state)
                        .font(.footnote)
                        .monospacedDigit()
                        .foregroundStyle(row.late ? Theme.danger : Theme.textMute)
                }
                .accessibilityElement(children: .combine)
                .padding(.bottom, 14)
                actions(ledger, state)
            } else {
                Text(verbatim: "Такого рахунку вже немає").font(.subheadline).foregroundStyle(Theme.textMute)
            }
        }
    }

    private func actions(_ ledger: Ledger, _ state: InvoiceState) -> some View {
        let desk = model.desk
        let failed: Phrase? = if case .failed(let why) = model.sharing {
            Phrase(text: why, hidden: why)
        } else {
            nil
        }
        return VStack(spacing: 10) {
            if desk == nil {
                why("Чернетки не відкрилися: змінити чи отримати файл звідси не можна")
            } else if state.canMark {
                if state.paid {
                    Button { unpay() } label: {
                        Text(verbatim: desk?.action == .paid(no) ? "Знімаю…" : "Зняти оплату")
                    }
                    .buttonStyle(Quiet())
                } else {
                    Button { mark(true) } label: {
                        Text(verbatim: desk?.action == .paid(no) ? "Позначаю…" : "Позначити оплаченим")
                    }
                    .buttonStyle(Main())
                }
            } else {
                why(ledger.projects(filter: .all, drafts: nil).lockedNote
                    ?? "Номер рахунку приховано: позначте на Mac")
            }
            if desk != nil {
                if state.hasFile {
                    Button { share() } label: {
                        Text(verbatim: model.sharing == .preparing ? "Готую PDF…"
                            : desk?.action == .file(no) ? "Отримую файл…" : "Поділитися рахунком")
                    }
                    .buttonStyle(Quiet())
                } else {
                    why("Файл цього рахунку — лише на Mac")
                }
            }
            NoticeLine(text: failed ?? desk?.notice?.text, good: failed == nil && desk?.notice?.good == true)
        }
        .allowsHitTesting(seen)
        .task {
            try? await Task.sleep(for: .milliseconds(600))
            seen = true
        }
        // Як у картці операції: на найбільших шрифтах рвалися б слова в кнопках.
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
    }

    private func why(_ text: String) -> some View {
        Text(verbatim: text)
            .font(.footnote)
            .foregroundStyle(Theme.textMute)
            .multilineTextAlignment(.center)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, minHeight: 50)
    }

    private func mark(_ paid: Bool) {
        guard let desk = model.desk, let ledger = model.ledger else { return }
        Task { await desk.send(.paid(no)) { try $0.preparePaid(ledger: ledger, no: no, paid: paid, now: model.now) } }
    }

    private func unpay() {
        let back = { @MainActor in model.presentBill(no) }
        model.ask("Зняти оплату?", "\(invoiceTitle(no)) знову чекатиме оплати.",
                  yes: "Зняти оплату", no: "Лишити оплаченим", danger: true, back: back)
        {
            back()
            mark(false)
        }
    }

    private func share() {
        guard let desk = model.desk, model.sharing != .preparing else { return }
        if case .failed = model.sharing { model.sharing = .idle }
        Task {
            let sent = await desk.send(.file(no)) { try $0.prepareFile(no: no) }
            // Шторку вже закрили: вікно «Поділитися» з нізвідки лякає.
            guard let file = sent?.file, model.sheet?.id == Self.id(no) else { return }
            await model.share(html: file.html(), name: file.name(), from: Self.id(no))
        }
    }
}

private struct IssuedSheet: View {
    let model: AppModel
    let number: String
    let total: Sum?
    let note: Phrase?
    let file: InvoiceFile?

    var body: some View {
        let failed: Phrase? = if case .failed(let why) = model.sharing {
            Phrase(text: why, hidden: why)
        } else {
            nil
        }
        VStack(alignment: .leading, spacing: 10) {
            SheetTitle(title: "\(invoiceTitle(number)) виставлено").padding(.bottom, -10)
            if let total {
                SumText(total).font(.largeTitle.weight(.bold)).foregroundStyle(Theme.text)
            }
            NoticeLine(text: failed ?? note, good: false)
            if let file {
                Button {
                    Task { await model.share(html: file.html(), name: file.name(), from: "issued") }
                } label: {
                    Text(verbatim: model.sharing == .preparing ? "Готую PDF…" : "Поділитися")
                }
                .buttonStyle(Main())
            } else {
                Text(verbatim: "Файл можна взяти пізніше з картки рахунку")
                    .font(.footnote)
                    .foregroundStyle(Theme.textMute)
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, minHeight: 50)
            }
            Button { model.closeSheet() } label: {
                Text(verbatim: "Готово")
            }
            .buttonStyle(Quiet())
        }
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
    }
}
