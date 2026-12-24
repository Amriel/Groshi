import SwiftUI

extension AppModel {
    /// Зміна, про яку невідомо, чи дійшла. Повтор може виконати її саме зараз, тож спершу
    /// видно, що саме піде, і від неї можна відступитися.
    func presentRetry(_ row: PendingRow, retry: @escaping @MainActor () -> Void) {
        present("retry") { [unowned self] in RetrySheet(model: self, row: row, retry: retry) }
    }
}

private struct RetrySheet: View {
    let model: AppModel
    let row: PendingRow
    let retry: @MainActor () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            SheetTitle(title: row.title).padding(.bottom, -10)
            if let detail = row.detail {
                PhraseText(detail).font(.headline).monospacedDigit().foregroundStyle(Theme.text)
            }
            Group {
                Text(verbatim: "Звʼязок урвався, тож невідомо, чи ця зміна дійшла до Mac. Повтор довершить її зараз, а двічі вона не виконається.")
                Text(verbatim: "«Не повторювати» не скасовує того, що вже на Mac: дані оновляться, і буде видно, чи вона там.")
            }
            .font(.footnote)
            .foregroundStyle(Theme.textMute)
            .fixedSize(horizontal: false, vertical: true)
            Button {
                model.closeSheet()
                Task { await model.desk?.forget(row.handle) }
            } label: { Text(verbatim: "Не повторювати") }
                .buttonStyle(Quiet())
                .padding(.top, 6)
            Button {
                model.closeSheet()
                retry()
            } label: { Text(verbatim: "Повторити") }
                .buttonStyle(Main())
        }
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
    }
}
