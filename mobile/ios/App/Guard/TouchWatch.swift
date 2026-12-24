import SwiftUI
import UIKit

/// Помічає дотик і одразу відпускає його: кнопки, гортання й рух убік під ним працюють так,
/// ніби його немає. Потрібен лише відлікові бездіяльності на «Пораднику».
struct TouchWatch: UIGestureRecognizerRepresentable {
    let touched: () -> Void

    func makeUIGestureRecognizer(context: Context) -> Glance {
        Glance(touched)
    }

    func updateUIGestureRecognizer(_ glance: Glance, context: Context) {
        glance.touched = touched
    }

    final class Glance: UIGestureRecognizer {
        var touched: () -> Void

        init(_ touched: @escaping () -> Void) {
            self.touched = touched
            super.init(target: nil, action: nil)
            cancelsTouchesInView = false
            delaysTouchesEnded = false
        }

        override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
            touched()
            state = .failed
        }

        // Ні він нікому, ні йому ніхто не заважає.
        override func canPrevent(_ other: UIGestureRecognizer) -> Bool { false }
        override func canBePrevented(by other: UIGestureRecognizer) -> Bool { false }
    }
}
