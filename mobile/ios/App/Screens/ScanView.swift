import AVFoundation
import SwiftUI
import VisionKit

struct ScanView: View {
    let close: () -> Void
    let onCode: (String) -> Void
    @State private var allowed: Bool?

    var body: some View {
        VStack(spacing: 16) {
            Group {
                if allowed == true && DataScannerViewController.isAvailable {
                    Scanner { code in
                        close()
                        onCode(code)
                    }
                } else if allowed != nil {
                    Text(verbatim: "Камера недоступна. Дозвольте її в Параметрах.")
                        .multilineTextAlignment(.center)
                        .foregroundStyle(Theme.text)
                } else {
                    ProgressView()
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            Button { close() } label: { Text(verbatim: "Скасувати") }.buttonStyle(Quiet())
        }
        .task {
            allowed = await AVCaptureDevice.requestAccess(for: .video)
        }
    }
}

private struct Scanner: UIViewControllerRepresentable {
    let onCode: (String) -> Void

    func makeCoordinator() -> Coordinator {
        Coordinator(onCode: onCode)
    }

    func makeUIViewController(context: Context) -> DataScannerViewController {
        let scanner = DataScannerViewController(
            recognizedDataTypes: [.barcode(symbologies: [.qr])],
            isHighlightingEnabled: true)
        scanner.delegate = context.coordinator
        return scanner
    }

    func updateUIViewController(_ scanner: DataScannerViewController, context: Context) {
        if !context.coordinator.done && !scanner.isScanning {
            try? scanner.startScanning()
        }
    }

    static func dismantleUIViewController(_ scanner: DataScannerViewController, coordinator: Coordinator) {
        scanner.stopScanning()
    }

    @MainActor
    final class Coordinator: NSObject, DataScannerViewControllerDelegate {
        private let onCode: (String) -> Void
        /// Один скан — одна спроба підключення.
        private(set) var done = false

        init(onCode: @escaping (String) -> Void) {
            self.onCode = onCode
        }

        func dataScanner(_ scanner: DataScannerViewController, didAdd items: [RecognizedItem], allItems: [RecognizedItem]) {
            for case .barcode(let barcode) in items {
                guard !done, let text = barcode.payloadStringValue else { continue }
                done = true
                scanner.stopScanning()
                onCode(text)
            }
        }
    }
}
