import SwiftUI

/// Відкрито, а даних немає. Налаштування досяжні й звідси: там замок і стирання.
struct EmptyScreen: View {
    let model: AppModel

    var body: some View {
        FullScreen {
            if model.busy {
                ProgressView()
                FullTitle(title: "Отримуємо дані…")
            } else {
                FullTitle(title: "Даних ще немає")
                NoteText(text: model.note)
            }
        } bottom: {
            if !model.busy {
                Button { Task { await model.refresh() } } label: { Text(verbatim: "Спробувати ще раз") }
                    .buttonStyle(Main())
            }
            Button { model.presentSettings() } label: { Text(verbatim: "Налаштування") }
                .buttonStyle(Quiet())
        }
    }
}
