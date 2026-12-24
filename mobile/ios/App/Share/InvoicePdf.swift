import UIKit
import WebKit

/// HTML рахунку з Mac → PDF на телефоні. Документ має власний CSP; тут другий шар:
/// без скриптів, без сховища, без мережі й без переходів.
@MainActor
struct InvoicePdf {
    enum Failure: Error {
        case unreadable, rules, load, timeout, empty
    }

    /// Жодної мережі. `data:` лишається: ним вшитий підпис.
    static let blockAll = """
    [{"trigger":{"url-filter":".*"},"action":{"type":"block"}},
     {"trigger":{"url-filter":"^data:"},"action":{"type":"ignore-previous-rules"}}]
    """

    var rules = Self.blockAll
    var limit: Duration = .seconds(15)

    func make(_ html: Data) async throws -> Data {
        guard !html.isEmpty, let text = String(data: html, encoding: .utf8) else { throw Failure.unreadable }
        let end = ContinuousClock.now + limit
        let plain = try await render(text, until: end)
        // Одна сторінка — вигляд той самий, що з комп'ютера. Переносити рядки нема куди.
        guard plain.pages > 1 else { return plain.data }
        return try await render(Self.wholeRows(text), until: end).data
    }

    private func render(_ html: String, until end: ContinuousClock.Instant) async throws -> (data: Data, pages: Int) {
        let page = PageLoad()
        defer { page.close() }
        try await page.load(html, rules: rules, limit: end - ContinuousClock.now)
        try Task.checkCancellation()
        return try page.pdf()
    }

    /// WebKit ріже рядок таблиці між сторінками й `break-inside` на `tr` не слухає — лише на блоці.
    /// Тож кожен рядок стає окремою таблицею, а щоб колонки лишилися в лінію, їхні ширини задані:
    /// це шість колонок `invoiceHtml`. Додаємо тут, а не в шаблоні: його байти Mac звіряє пробою.
    private static func wholeRows(_ html: String) -> String {
        let widths = [5, 43, 12, 9, 15, 16].enumerated().map {
            "tr>:nth-child(\($0.offset + 1)):not([colspan]){width:\($0.element)%}"
        }.joined()
        let style = "<style>table,tbody{display:block}"
            + "tr{display:table;width:100%;table-layout:fixed;border-collapse:collapse;"
            + "break-inside:avoid;page-break-inside:avoid}"
            + "td{border-top-width:0;overflow-wrap:anywhere}"
            + widths + "tr>:last-child{width:16%}</style>"
        guard let head = html.range(of: "</head>", options: .caseInsensitive) else { return style + html }
        return html.replacingCharacters(in: head.lowerBound..<head.lowerBound, with: style)
    }
}

/// А4 і поля 12 мм: `@page` друк iOS не читає.
private final class SheetRenderer: UIPrintPageRenderer {
    static let paper = CGRect(x: 0, y: 0, width: 595.2, height: 841.8)
    /// Друк iOS кладе CSS-піксель у пункт, а браузери на Mac — у 0,75 пункта. Без стиску
    /// той самий рахунок виходив на третину крупнішим, ніж із комп'ютера.
    static let scale: CGFloat = 0.75
    private static let margin: CGFloat = 12 * 72 / 25.4

    override var paperRect: CGRect {
        Self.paper.applying(CGAffineTransform(scaleX: 1 / Self.scale, y: 1 / Self.scale))
    }

    override var printableRect: CGRect {
        paperRect.insetBy(dx: Self.margin / Self.scale, dy: Self.margin / Self.scale)
    }
}

/// Одне завантаження в один веб-вигляд поза екраном.
@MainActor
private final class PageLoad: NSObject, WKNavigationDelegate {
    private var web: WKWebView?
    private var waiting: CheckedContinuation<Void, Error>?
    private var result: Result<Void, Error>?
    private var deadline: Task<Void, Never>?
    private var started = false

    func load(_ html: String, rules: String, limit: Duration) async throws {
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                if let result { return continuation.resume(with: result) }
                if Task.isCancelled { return continuation.resume(throwing: CancellationError()) }
                waiting = continuation
                deadline = Task { [weak self] in
                    try? await Task.sleep(for: limit)
                    guard !Task.isCancelled else { return }
                    self?.finish(.failure(InvoicePdf.Failure.timeout))
                }
                compile(html, rules)
            }
        } onCancel: {
            Task { @MainActor in self.finish(.failure(CancellationError())) }
        }
    }

    private func compile(_ html: String, _ rules: String) {
        guard let store = WKContentRuleListStore.default() else {
            return finish(.failure(InvoicePdf.Failure.rules))
        }
        store.compileContentRuleList(forIdentifier: "invoice-offline",
                                     encodedContentRuleList: rules) { [weak self] list, _ in
            MainActor.assumeIsolated {
                guard let self, self.result == nil else { return }
                // Без списку не завантажуємо взагалі.
                guard let list else { return self.finish(.failure(InvoicePdf.Failure.rules)) }
                self.open(html, list)
            }
        }
    }

    private func open(_ html: String, _ list: WKContentRuleList) {
        let setup = WKWebViewConfiguration()
        setup.websiteDataStore = .nonPersistent()
        setup.defaultWebpagePreferences.allowsContentJavaScript = false
        // Інакше друк викидає фони, і білий заголовок таблиці зникає на білому.
        setup.preferences.shouldPrintBackgrounds = true
        setup.userContentController.add(list)
        let web = WKWebView(frame: SheetRenderer.paper, configuration: setup)
        web.navigationDelegate = self
        self.web = web
        web.loadHTMLString(html, baseURL: nil)
    }

    private func finish(_ outcome: Result<Void, Error>) {
        guard result == nil else { return }
        result = outcome
        deadline?.cancel()
        waiting?.resume(with: outcome)
        waiting = nil
    }

    func close() {
        deadline?.cancel()
        web?.stopLoading()
        web?.navigationDelegate = nil
        web = nil
    }

    func pdf() throws -> (data: Data, pages: Int) {
        guard let web else { throw InvoicePdf.Failure.load }
        let renderer = SheetRenderer()
        renderer.addPrintFormatter(web.viewPrintFormatter(), startingAtPageAt: 0)
        let count = renderer.numberOfPages
        guard count > 0 else { throw InvoicePdf.Failure.empty }
        renderer.prepare(forDrawingPages: NSRange(location: 0, length: count))
        let data = UIGraphicsPDFRenderer(bounds: SheetRenderer.paper).pdfData { context in
            for index in 0..<count {
                context.beginPage()
                context.cgContext.scaleBy(x: SheetRenderer.scale, y: SheetRenderer.scale)
                renderer.drawPage(at: index, in: renderer.paperRect)
            }
        }
        return (data, count)
    }

    /// Лише перше завантаження самого документа; усе наступне — заборонено.
    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping @MainActor @Sendable (WKNavigationActionPolicy) -> Void)
    {
        let first = !started && action.targetFrame?.isMainFrame == true
            && action.request.url?.absoluteString == "about:blank"
        if first { started = true }
        decisionHandler(first ? .allow : .cancel)
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        finish(.success(()))
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        finish(.failure(InvoicePdf.Failure.load))
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!,
                 withError error: Error)
    {
        finish(.failure(InvoicePdf.Failure.load))
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        finish(.failure(InvoicePdf.Failure.load))
    }
}
