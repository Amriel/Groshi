import SwiftUI

struct GoneScreen: View {
    let model: AppModel
    let reason: Gone

    /// «Стерто» пишемо лише коли стирання справді вдалося.
    static func title(_ reason: Gone, _ state: WipeState) -> String {
        switch state {
        case .running: "Стираємо дані…"
        case .failed: "Не все стерлося. Спробуйте ще раз"
        case .idle:
            switch reason {
            case .revoked: "Цей телефон відʼєднано"
            case .keyLost: "Ключ зник: на iPhone змінили Face ID або прибрали код-пароль. Підключіть знову біля Mac"
            case .wiped: "Дані стерто"
            }
        }
    }

    var body: some View {
        FullScreen {
            if model.wipeState == .running { ProgressView() }
            let title = Self.title(reason, model.wipeState)
            // «Ключ зник» — ціле речення, крупним воно не читається.
            if reason == .keyLost && model.wipeState == .idle {
                Text(verbatim: title)
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(Theme.text)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityAddTraits(.isHeader)
            } else {
                FullTitle(title: title,
                          text: model.wipeState == .idle
                              ? "Копію даних і ключ стерто. Щоб повернути доступ, підключіть телефон знову біля Mac."
                              : nil)
            }
        } bottom: {
            switch model.wipeState {
            case .running: EmptyView()
            case .failed:
                Button { model.retryWipe() } label: { Text(verbatim: "Повторити") }.buttonStyle(Main())
            case .idle:
                Button { model.pairAgain() } label: { Text(verbatim: "Підключити знову") }.buttonStyle(Main())
            }
        }
    }
}
