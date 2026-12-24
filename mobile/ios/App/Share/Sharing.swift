import Foundation

enum SharingState: Equatable {
    case idle, preparing, open
    case failed(String)
}

private let pdfFailed = "Не вийшло зробити PDF. Спробуйте ще раз"

extension AppModel {
    /// Вхід для екрана рахунку. HTML і PDF ніде не зберігаються, крім тимчасового файла вікна.
    func share(html: Data, name: String, from sheet: String? = nil) async {
        guard stage == .open, sharing != .preparing else { return }
        shareDesk.close()
        sharing = .preparing
        let gen = generation
        let task = Task { try await InvoicePdf().make(html) }
        shareTask = task
        let made = await withTaskCancellationHandler {
            await task.result
        } onCancel: {
            task.cancel()
        }
        // Замок устиг раніше: PDF нікому не потрібен.
        guard gen == generation else { return }
        shareTask = nil
        // Шторку закрили чи відкрили іншу: над нею цей файл був би чужим.
        if let sheet, self.sheet?.id != sheet {
            sharing = .idle
            return
        }
        do {
            try shareDesk.open(made.get(), name: name) { [weak self] in
                self?.sharing = .idle
            }
            sharing = .open
        } catch is CancellationError {
            sharing = .idle
        } catch {
            sharing = .failed(pdfFailed)
        }
    }

    /// Замок і стирання: підготовку скасовано, вікно закрито, файл стерто.
    func endSharing() {
        shareTask?.cancel()
        shareTask = nil
        shareDesk.close()
        sharing = .idle
    }
}
