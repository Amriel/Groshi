import UIKit

/// Вікно «Поділитися». Вставне, щоб тести не відкривали справжнього.
@MainActor
protocol ShareWindow {
    /// `closed` кличеться, коли вікно закрили самі; повертає спосіб прибрати його примусово.
    func show(_ file: URL, closed: @escaping @MainActor () -> Void) throws -> @MainActor () -> Void
}

/// Тримає тимчасовий PDF і вікно над ним. Поза замком файл живе лише поки вікно відкрите.
@MainActor
final class ShareDesk {
    private static let prefix = "share-"

    private let root: URL
    private let window: any ShareWindow
    private var folder: URL?
    private var dismiss: (@MainActor () -> Void)?

    init(root: URL = URL.temporaryDirectory, window: (any ShareWindow)? = nil) {
        self.root = root
        self.window = window ?? SystemShareWindow()
    }

    func open(_ pdf: Data, name: String, closed: @escaping @MainActor () -> Void) throws {
        close()
        var folder = root.appending(path: Self.prefix + UUID().uuidString, directoryHint: .isDirectory)
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true,
                                                    attributes: [.protectionKey: FileProtectionType.complete])
            self.folder = folder
            var values = URLResourceValues()
            values.isExcludedFromBackup = true
            try folder.setResourceValues(values)
            var file = folder.appending(path: Self.fileName(name), directoryHint: .notDirectory)
            try pdf.write(to: file, options: .completeFileProtection)
            try file.setResourceValues(values)
            let ours = folder
            dismiss = try window.show(file) { [weak self] in
                // Пізнє закриття старого вікна не чіпає нового файла.
                guard let self, self.folder == ours else { return }
                self.dismiss = nil
                self.remove()
                closed()
            }
        } catch {
            remove()
            throw error
        }
    }

    /// Замок: вікно геть без анімації, файл стерто.
    func close() {
        dismiss?()
        dismiss = nil
        remove()
    }

    /// Вбита посеред показу апка лишає теку; прибираємо всі на старті.
    func sweep() {
        let left = try? FileManager.default.contentsOfDirectory(at: root, includingPropertiesForKeys: nil)
        for url in left ?? [] where url.lastPathComponent.hasPrefix(Self.prefix) {
            try? FileManager.default.removeItem(at: url)
        }
    }

    private func remove() {
        if let folder { try? FileManager.default.removeItem(at: folder) }
        folder = nil
    }

    /// Назва з даних Mac: не має вивести з теки чи сховати файл.
    static func fileName(_ name: String) -> String {
        let safe = String(name.unicodeScalars.map {
            $0 == "/" || $0 == "\\" || $0 == ":" || CharacterSet.controlCharacters.contains($0) ? "-" : Character($0)
        }).trimmingCharacters(in: CharacterSet(charactersIn: ". "))
        var stem = safe.lowercased().hasSuffix(".pdf") ? String(safe.dropLast(4)) : safe
        // Межа файлової системи — 255 байтів.
        while stem.utf8.count > 200 { stem.removeLast() }
        return (stem.isEmpty ? "рахунок" : stem) + ".pdf"
    }
}

private struct NoPresenter: Error {}

/// `UIActivityViewController` з верхнього контролера, а не `.sheet`: замок мусить прибрати його одразу.
struct SystemShareWindow: ShareWindow {
    func show(_ file: URL, closed: @escaping @MainActor () -> Void) throws -> @MainActor () -> Void {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        let scene = scenes.first { $0.activationState == .foregroundActive } ?? scenes.first
        // Заставка замка — теж вікно, вищого рівня: з неї не показуємо.
        let windows = scene?.windows.filter { $0.windowLevel == .normal && !$0.isHidden } ?? []
        guard var top = (windows.first { $0.isKeyWindow } ?? windows.first)?.rootViewController else {
            throw NoPresenter()
        }
        while let next = top.presentedViewController, !next.isBeingDismissed { top = next }
        let sheet = UIActivityViewController(activityItems: [file], applicationActivities: nil)
        // Обидві дії просять дозволів, яких в апки немає.
        sheet.excludedActivityTypes = [.saveToCameraRoll, .assignToContact]
        sheet.completionWithItemsHandler = { [weak sheet] activity, completed, _, _ in
            MainActor.assumeIsolated {
                // Скасували всередині обраної дії — саме вікно ще відкрите, файл йому потрібен.
                if !completed, activity != nil, sheet?.viewIfLoaded?.window != nil { return }
                closed()
            }
        }
        // Інакше iPad падає.
        sheet.popoverPresentationController?.sourceView = top.view
        sheet.popoverPresentationController?.sourceRect = CGRect(x: top.view.bounds.midX, y: top.view.bounds.midY,
                                                                 width: 0, height: 0)
        top.present(sheet, animated: true)
        return { [weak sheet] in
            sheet?.completionWithItemsHandler = nil
            sheet?.presentingViewController?.dismiss(animated: false)
        }
    }
}
