import SwiftUI

extension AppModel {
    func presentSettings() {
        // Відповідь про іншу зміну тут була б про чуже.
        desk?.dismissNotice()
        present("settings") { [unowned self] in SettingsSheet(model: self) }
    }

    /// `back` — куди веде «Не стирати».
    func presentWipe(back: @escaping @MainActor () -> Void) {
        present("wipe") { [unowned self] in WipeSheet(keep: back) { self.wipe() } }
    }
}

struct SettingsSheet: View {
    let model: AppModel

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(verbatim: "Налаштування")
                .font(.title2.weight(.bold))
                .dynamicTypeSize(...DynamicTypeSize.accessibility2)
                .foregroundStyle(Theme.text)
                .accessibilityAddTraits(.isHeader)
            caption("Вигляд")
            look
            caption("Захист")
            guardRows
            if model.ledger != nil {
                caption("Mac і джерела")
                sources
            }
            Text(verbatim: "Звідси можна міняти кошториси, рахунки, підписки, операції й борги, і лише з дозволу на Mac. Переказати гроші апка не може, банківських ключів на телефоні немає.")
                .font(.footnote)
                .foregroundStyle(Theme.textMute)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.vertical, 14)
            Button {
                model.presentWipe { model.presentSettings() }
            } label: { Text(verbatim: "Стерти дані з телефона") }
                .buttonStyle(Danger())
            Button { model.closeSheet() } label: { Text(verbatim: "Готово") }
                .buttonStyle(Quiet())
        }
    }

    private func caption(_ text: String) -> some View {
        Text(verbatim: text)
            .font(.footnote)
            .foregroundStyle(Theme.textMute)
            .padding(.horizontal, 2)
            .padding(.top, 16)
            .padding(.bottom, 8)
            .accessibilityAddTraits(.isHeader)
    }

    private var look: some View {
        Card(fill: Theme.surface2) {
            Segments(items: ThemeChoice.allCases, selected: model.theme, title: \.title) { model.theme = $0 }
            currencyPick
            Rule()
            Button { model.hideAtLaunch.toggle() } label: {
                HStack(spacing: 12) {
                    VStack(alignment: .leading, spacing: 1) {
                        Text(verbatim: "Ховати суми при запуску")
                            .font(.subheadline.weight(.medium))
                            .foregroundStyle(Theme.text)
                        Text(verbatim: "Показати їх можна оком угорі")
                            .font(.footnote)
                            .foregroundStyle(Theme.textMute)
                    }
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    Knob(on: model.hideAtLaunch)
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 12)
                .contentShape(Rectangle())
            }
            .buttonStyle(RowPress())
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isToggle)
            .accessibilityValue(Text(verbatim: model.hideAtLaunch ? "увімкнено" : "вимкнено"))
        }
    }

    /// Курс показуємо для вибраної валюти, а на гривні — для другої (долара).
    @ViewBuilder private var currencyPick: some View {
        let list = model.ledger?.currencies() ?? []
        let shown = model.ledger?.shown()
        if list.count > 1 {
            Rule()
            Segments(items: list.map(\.code), selected: shown ?? "", title: { code in
                list.first { $0.code == code }.map { "\($0.sign) \($0.name)" } ?? code
            }) { model.currency = $0 }
            let rate = list.first { $0.code == shown && !$0.rate.isEmpty } ?? list.first { $0.code == "USD" }
                ?? list.first { !$0.rate.isEmpty }
            if let rate {
                Text(verbatim: rate.rate)
                    .font(.footnote)
                    .monospacedDigit()
                    .foregroundStyle(Theme.textMute)
                    .padding(.horizontal, 16)
                    .padding(.bottom, 10)
            }
        }
    }

    private var guardRows: some View {
        Card(fill: Theme.surface2) {
            ValueLine(title: "Вхід", value: "Face ID")
            Rule()
            ValueLine(title: "Замикається", value: "одразу після виходу")
            Rule()
            ValueLine(title: "Копія без звʼязку", value: "до 14 днів")
            Rule()
            Button { model.lock(manual: true) } label: {
                RowLine(title: "Заблокувати зараз", tail: { Icon(name: "i-lock") })
            }
            .buttonStyle(RowPress())
        }
    }

    @ViewBuilder private var sources: some View {
        if let status = model.ledger?.status(now: model.now, reach: model.reach) {
            Card(fill: Theme.surface2) {
                ValueLine(title: "Mac вдома", value: status.mac.text,
                          dot: status.mac.warn ? Theme.warn : model.reach == .ok ? Theme.success : Theme.textMute)
                Rule()
                ValueLine(title: "Канал", value: "Tailscale і ключ пристрою")
                ForEach(status.sources, id: \.name) { source in
                    Rule()
                    ValueLine(title: source.name, value: source.age, dot: source.warn ? Theme.warn : Theme.success)
                }
                Rule()
                ValueLine(title: "Автооновлення на Mac", value: status.auto,
                          dot: status.auto == "вимкнене" ? Theme.warn : nil)
                if let bank = model.ledger?.bank(), let desk = model.desk {
                    Rule()
                    askBank(bank, desk)
                }
                #if DEBUG
                if let ms = model.fetchMs {
                    Rule()
                    ValueLine(title: "Оновлення зайняло", value: "\(ms) мс")
                }
                #endif
            }
            if status.auto == "вимкнене" {
                Text(verbatim: "Дані на Mac оновлюються лише вручну.")
                    .font(.footnote)
                    .foregroundStyle(Theme.warn)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.top, 8)
            }
        }
    }
}

private extension SettingsSheet {
    /// Свіжі операції просить Mac: ключ банку є лише там.
    func askBank(_ bank: BankView, _ desk: Desk) -> some View {
        let flying = desk.action == .bank
        // Відповідь стоїть у тому самому рядку: місце під неї є завжди.
        let answer = desk.last == .bank ? desk.notice : nil
        return Button { model.askBank() } label: {
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: "Оновити банк зараз").font(.subheadline.weight(.medium))
                    .foregroundStyle(Theme.accentInk)
                Text(verbatim: flying ? "Прошу Mac…" : answer?.text.text ?? bank.text)
                    .font(.footnote)
                    .foregroundStyle(answer.map { $0.good ? Theme.success : Theme.warn } ?? Theme.textMute)
                    .lineLimit(2, reservesSpace: true)
            }
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .disabled(desk.action != nil || bank.busy)
        .accessibilityElement(children: .combine)
    }
}

/// «Назва — значення» в налаштуваннях.
private struct ValueLine: View {
    let title: String
    let value: String
    var dot: Color?
    @Environment(\.dynamicTypeSize) private var size

    var body: some View {
        TitleAmount(stacked: size.isAccessibilitySize) {
            Text(verbatim: title)
                .font(.subheadline.weight(.medium))
                .foregroundStyle(Theme.text)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 8) {
                if let dot { CatDot(dot) }
                Text(verbatim: value)
                    .font(.footnote.weight(.medium))
                    .monospacedDigit()
                    .foregroundStyle(Theme.text)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .frame(maxWidth: .infinity, minHeight: 56, alignment: .leading)
        .accessibilityElement(children: .combine)
    }
}

private struct Knob: View {
    let on: Bool
    @Environment(\.accessibilityReduceMotion) private var still

    var body: some View {
        Circle()
            .fill(Theme.knob)
            .frame(width: 22, height: 22)
            .padding(3)
            .frame(width: 46, height: 28, alignment: on ? .trailing : .leading)
            .background(on ? Theme.success : Theme.axis, in: Capsule())
            .animation(still ? nil : .easeOut(duration: 0.16), value: on)
            .accessibilityHidden(true)
    }
}

/// Власна шторка замість системного діалогу.
struct WipeSheet: View {
    let keep: @MainActor () -> Void
    let confirm: @MainActor () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(verbatim: "Стерти дані з телефона?")
                .font(.title2.weight(.bold))
                .dynamicTypeSize(...DynamicTypeSize.accessibility2)
                .foregroundStyle(Theme.text)
                .accessibilityAddTraits(.isHeader)
            Text(verbatim: "На Mac нічого не зміниться. Щоб знову бачити гроші тут, телефон доведеться підключити біля Mac.")
                .font(.footnote)
                .foregroundStyle(Theme.textMute)
                .padding(.bottom, 4)
            Button { keep() } label: { Text(verbatim: "Не стирати") }.buttonStyle(Quiet())
            Button { confirm() } label: { Text(verbatim: "Стерти") }.buttonStyle(Danger())
        }
        .fixedSize(horizontal: false, vertical: true)
    }
}
