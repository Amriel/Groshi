import Foundation
import Network
import PDFKit
import Testing
import UIKit
@testable import Groshi

/// Штучний рахунок тієї ж будови, що з Mac.
private func invoice(rows: Int = 3, tall: Bool = false, head: String = "", extra: String = "") -> Data {
    let lines = (1...rows).map {
        // Висока комірка: лише на такій видно, що рядок розрізано між сторінками.
        let text = tall ? "початок\($0).<br>друге<br>третє<br>четверте<br>кінець\($0)." : "Монтаж ролика, серія \($0)"
        return "<tr><td>\($0)</td><td>\(text)</td><td>день</td><td class=\"n\">1</td>"
            + "<td class=\"n\">100.00</td><td class=\"n\">100.00</td></tr>"
    }.joined()
    return Data("""
    <!doctype html><html lang="uk"><head><meta charset="utf-8">\(head)
    <title>INV-2026-777</title>
    <style>
      body{font:13px/1.45 Arial,sans-serif;color:#111;max-width:820px;margin:0 auto;padding:44px 40px;background:#fff}
      table{width:100%;border-collapse:collapse}
      th{background:#3a3f45;color:#fff;text-align:left;padding:7px 8px}
      td{border:1px solid #ccc;padding:6px 8px}
      td.n{text-align:right}
      @media print{ body{padding:24px 8mm} @page{size:A4;margin:12mm} }
    </style></head><body>
    <h1>РАХУНОК-АКТ № INV-2026-777</h1>
    <table><tr><th>#</th><th>Опис</th><th>Од.</th><th>К-сть</th><th>Ціна</th><th>Сума</th></tr>
    \(lines)</table>
    <p>До сплати: 4321.50 USD</p>
    \(extra)
    </body></html>
    """.utf8)
}

/// Рахує зʼєднання на локальному порту.
private final class Listener: @unchecked Sendable {
    private let listener: NWListener
    private let lock = NSLock()
    private var count = 0

    var hits: Int { lock.withLock { count } }

    init() throws {
        listener = try NWListener(using: .tcp, on: .any)
        listener.newConnectionHandler = { [weak self] connection in
            self?.lock.withLock { self?.count += 1 }
            connection.cancel()
        }
    }

    func start() async -> UInt16 {
        await withCheckedContinuation { continuation in
            listener.stateUpdateHandler = { [listener] state in
                if case .ready = state {
                    listener.stateUpdateHandler = nil
                    continuation.resume(returning: listener.port?.rawValue ?? 0)
                }
            }
            listener.start(queue: .global())
        }
    }

    deinit { listener.cancel() }
}

private func files(_ folder: URL) -> [String] {
    (try? FileManager.default.contentsOfDirectory(atPath: folder.path())) ?? []
}

private func document(_ pdf: Data) throws -> PDFDocument {
    #expect(pdf.starts(with: Data("%PDF".utf8)))
    return try #require(PDFDocument(data: pdf))
}

// Веб-вигляд і таймер — справжні, тож по черзі й із запасом часу.
@MainActor @Suite(.serialized, .timeLimit(.minutes(3)))
struct ShareTests {
    /// Межа апки (15 с) — для людини, що чекає на рахунок. На спільному Mac GitHub головний потік
    /// ділять усі набори: таймер спрацьовував на 24-й секунді, і падав вигляд PDF, а не його швидкість.
    /// Дві підготовки по хвилині ще вміщаються в строк тесту.
    private func patient(_ rules: String = InvoicePdf.blockAll) -> InvoicePdf {
        InvoicePdf(rules: rules, limit: .seconds(60))
    }

    @Test func shortInvoiceIsOneA4Page() async throws {
        let pdf = try document(try await patient().make(invoice()))
        #expect(pdf.pageCount == 1)
        let box = try #require(pdf.page(at: 0)).bounds(for: .mediaBox)
        #expect(abs(box.width - 595.2) < 1 && abs(box.height - 841.8) < 1)
        let text = try #require(pdf.string)
        #expect(text.contains("INV-2026-777"))
        #expect(text.contains("4321.50"))
        #expect(text.contains("Монтаж"))
    }

    @Test func longInvoiceSplitsWithoutCuttingRows() async throws {
        let pdf = try document(try await patient().make(invoice(rows: 60, tall: true)))
        #expect(pdf.pageCount > 1)
        let pages = (0..<pdf.pageCount).map { pdf.page(at: $0)?.string ?? "" }
        // Початок і кінець кожного рядка — на одній і тій самій сторінці, і лише раз.
        for row in 1...60 {
            let first = pages.indices.filter { pages[$0].contains("початок\(row).") }
            let last = pages.indices.filter { pages[$0].contains("кінець\(row).") }
            #expect(first.count == 1 && first == last, "рядок \(row): \(first) \(last)")
        }
    }

    @Test func dataImageIsDrawn() async throws {
        let size = CGSize(width: 200, height: 80)
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let red = UIGraphicsImageRenderer(size: size, format: format).pngData {
            UIColor(red: 1, green: 0, blue: 0, alpha: 1).setFill()
            $0.fill(CGRect(origin: .zero, size: size))
        }
        let image = "<img src=\"data:image/png;base64,\(red.base64EncodedString())\" alt=\"\">"
        let csp = "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; "
            + "style-src 'unsafe-inline'; img-src data:\">"
        let with = try await patient().make(invoice(head: csp, extra: image))
        let without = try await patient().make(invoice(head: csp))
        #expect(try redPixels(with) > 1000)
        #expect(try redPixels(without) == 0)
    }

    /// Друк iOS типово викидає фони: білий заголовок таблиці ставав невидимим.
    @Test func tableHeaderKeepsItsBackground() async throws {
        let pdf = try await patient().make(invoice())
        // #3a3f45
        #expect(try pixels(pdf) { $0 > 45 && $0 < 75 && $1 > 50 && $1 < 80 && $2 > 55 && $2 < 85 } > 3000)
    }

    private func redPixels(_ data: Data) throws -> Int {
        try pixels(data) { $0 > 200 && $1 < 60 && $2 < 60 }
    }

    private func pixels(_ data: Data, _ matches: (UInt8, UInt8, UInt8) -> Bool) throws -> Int {
        let page = try #require(try document(data).page(at: 0))
        let image = try #require(page.thumbnail(of: CGSize(width: 595, height: 842), for: .mediaBox).cgImage)
        var bytes = [UInt8](repeating: 0, count: image.width * image.height * 4)
        let context = try #require(CGContext(
            data: &bytes, width: image.width, height: image.height, bitsPerComponent: 8,
            bytesPerRow: image.width * 4, space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
        return stride(from: 0, to: bytes.count, by: 4).filter { matches(bytes[$0], bytes[$0 + 1], bytes[$0 + 2]) }.count
    }

    @Test func nothingReachesTheNetwork() async throws {
        let listener = try Listener()
        let port = await listener.start()
        let base = "http://127.0.0.1:\(port)"
        // Без CSP у документі: перевіряємо саме наш шар.
        let head = "<link rel=\"stylesheet\" href=\"\(base)/a.css\">"
            + "<meta http-equiv=\"refresh\" content=\"0;url=\(base)/go\">"
        let extra = "<img src=\"\(base)/x.png\"><iframe src=\"\(base)/f\"></iframe>"
        let html = invoice(head: head, extra: extra)

        _ = try await patient().make(html)
        try await Task.sleep(for: .milliseconds(500))
        #expect(listener.hits == 0)

        // Контроль: зі списком, що нічого не ловить, той самий документ до порту доходить.
        let open = #"[{"trigger":{"url-filter":"nothing-matches-this"},"action":{"type":"block"}}]"#
        _ = try? await patient(open).make(html)
        try await Task.sleep(for: .milliseconds(500))
        #expect(listener.hits > 0)
    }

    @Test func noRulesNoLoad() async {
        await #expect(throws: InvoicePdf.Failure.rules) {
            try await patient("не список").make(invoice())
        }
    }

    @Test func slowPreparationGivesUp() async {
        await #expect(throws: InvoicePdf.Failure.timeout) {
            try await InvoicePdf(limit: .zero).make(invoice())
        }
    }

    @Test func cancelStopsPreparation() async {
        let task = Task { try await InvoicePdf().make(invoice()) }
        task.cancel()
        await #expect(throws: CancellationError.self) { try await task.value }
    }

    @Test func nameStaysInsideItsFolder() {
        #expect(ShareDesk.fileName("INV-2026-042") == "INV-2026-042.pdf")
        #expect(ShareDesk.fileName("../../flags/installed") == "-..-flags-installed.pdf")
        #expect(ShareDesk.fileName("..") == "рахунок.pdf")
        #expect(ShareDesk.fileName("a.pdf") == "a.pdf")
        #expect(ShareDesk.fileName(String(repeating: "я", count: 400)).utf8.count <= 204)
    }

    private func shared() async throws -> (Rig, URL) {
        let rig = await Rig.opened()
        await rig.model.share(html: invoice(), name: "INV-2026-777")
        #expect(rig.model.sharing == .open)
        let file = try #require(rig.window.shown.last)
        #expect(file.lastPathComponent == "INV-2026-777.pdf")
        #expect(file.deletingLastPathComponent().lastPathComponent.hasPrefix("share-"))
        #expect(try Data(contentsOf: file).starts(with: Data("%PDF".utf8)))
        let folder = try file.deletingLastPathComponent().resourceValues(forKeys: [.isExcludedFromBackupKey])
        #expect(folder.isExcludedFromBackup == true)
        return (rig, file)
    }

    @Test func closingErasesFile() async throws {
        let (rig, _) = try await shared()
        rig.window.close()
        #expect(rig.model.sharing == .idle)
        #expect(files(rig.scratch).isEmpty)
    }

    @Test func lockClosesWindowAndErasesFile() async throws {
        let (rig, _) = try await shared()
        rig.model.lock()
        #expect(rig.window.dismissed == 1)
        #expect(rig.model.sharing == .idle)
        #expect(files(rig.scratch).isEmpty)
    }

    @Test func startSweepsLeftovers() async throws {
        let (rig, _) = try await shared()
        let older = rig.scratch.appending(path: "share-old", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: older, withIntermediateDirectories: true)
        _ = rig.relaunched()
        #expect(files(rig.scratch).isEmpty)
    }

    @Test func lockDuringPreparationShowsNothing() async {
        let rig = await Rig.opened()
        let sharing = Task { await rig.model.share(html: invoice(), name: "x") }
        while rig.model.sharing != .preparing { await Task.yield() }
        rig.model.lock()
        await sharing.value
        #expect(rig.window.shown.isEmpty)
        #expect(rig.model.sharing == .idle)
        #expect(files(rig.scratch).isEmpty)
    }

    /// Поки готувався PDF, відкрили картку іншого рахунку.
    @Test func anotherSheetGetsNoForeignFile() async {
        let rig = await Rig.opened()
        rig.model.presentBill("1")
        let from = rig.model.sheet?.id
        let sharing = Task { await rig.model.share(html: invoice(), name: "1", from: from) }
        while rig.model.sharing != .preparing { await Task.yield() }
        rig.model.presentBill("2")
        await sharing.value
        #expect(rig.window.shown.isEmpty)
        #expect(rig.model.sharing == .idle)
        #expect(files(rig.scratch).isEmpty)
    }

    @Test func badDocumentSaysSo() async {
        let rig = await Rig.opened()
        await rig.model.share(html: Data([0xff, 0xfe, 0xff]), name: "x")
        #expect(rig.model.sharing == .failed("Не вийшло зробити PDF. Спробуйте ще раз"))
        #expect(rig.window.shown.isEmpty)
        rig.model.lock()
        #expect(rig.model.sharing == .idle)
    }

    @Test func openWindowWaitsThreeMinutes() async throws {
        let (rig, _) = try await shared()
        rig.model.resigned()
        await rig.log.wait("clock.sleep")
        rig.time.advance(10)
        rig.model.lockIfIdle()
        #expect(rig.model.stage == .open)
        rig.time.advance(169)
        rig.model.lockIfIdle()
        #expect(rig.model.stage == .open)
        rig.time.advance(1)
        await rig.model.idleTimer?.value
        #expect(rig.model.stage == .locked)
        #expect(files(rig.scratch).isEmpty)
    }

    @Test func backgroundLocksAtOnce() async throws {
        let (rig, _) = try await shared()
        rig.model.resigned()
        rig.model.lock()
        #expect(rig.model.stage == .locked)
        #expect(rig.window.dismissed == 1)
        #expect(files(rig.scratch).isEmpty)
    }

    @Test func tenSecondsAgainAfterClose() async throws {
        let (rig, _) = try await shared()
        rig.model.resigned()
        await rig.log.wait("clock.sleep")
        // Вікно закрилося, поки апка ще неактивна: відлік заново й уже короткий.
        rig.window.close()
        while rig.log.count("clock.sleep") < 2 { await Task.yield() }
        rig.time.advance(10)
        await rig.model.idleTimer?.value
        #expect(rig.model.stage == .locked)
    }
}
