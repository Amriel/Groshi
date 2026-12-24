import SwiftUI
import UIKit

/// Рух убік. `DragGesture` тут не годиться: навіть `simultaneousGesture` забирає
/// палець собі, і сторінка з такої картки не гортається. Цей розпізнавач на
/// вертикальному русі не починається зовсім.
struct SideSwipe: UIGestureRecognizerRepresentable {
    var yields = false
    /// Чи є куди: `true` — палець пішов праворуч. Нема — рух дістається вкладкам.
    let can: (Bool) -> Bool
    let act: (Bool) -> Void

    func makeCoordinator(converter: CoordinateSpaceConverter) -> Sideways {
        Sideways(yields: yields)
    }

    func makeUIGestureRecognizer(context: Context) -> UIPanGestureRecognizer {
        context.coordinator.recognizer(can)
    }

    func updateUIGestureRecognizer(_ pan: UIPanGestureRecognizer, context: Context) {
        context.coordinator.can = can
    }

    func handleUIGestureRecognizerAction(_ pan: UIPanGestureRecognizer, context: Context) {
        guard pan.state == .ended else { return }
        let moved = pan.translation(in: pan.view)
        guard abs(moved.x) > 30, abs(moved.x) > abs(moved.y) else { return }
        act(moved.x > 0)
    }
}

/// Рух убік по всьому екрану, за пальцем: ним міняються вкладки.
struct PageSwipe: UIGestureRecognizerRepresentable {
    let pager: Pager

    func makeCoordinator(converter: CoordinateSpaceConverter) -> Sideways {
        Sideways(yields: true)
    }

    func makeUIGestureRecognizer(context: Context) -> UIPanGestureRecognizer {
        context.coordinator.recognizer { [pager] in pager.next(right: $0) != nil }
    }

    func handleUIGestureRecognizerAction(_ pan: UIPanGestureRecognizer, context: Context) {
        let x = pan.translation(in: pan.view).x
        switch pan.state {
        case .began: pager.begin(right: pan.velocity(in: pan.view).x > 0)
        case .changed: pager.move(x)
        case .ended: pager.end(x, speed: pan.velocity(in: pan.view).x)
        case .cancelled, .failed: pager.end(0, speed: 0)
        default: break
        }
    }
}

final class Sideways: NSObject, UIGestureRecognizerDelegate {
    var can: (Bool) -> Bool = { _ in true }
    /// Поступається тому, що саме їздить убік: картці місяця, графіку, фільтрам.
    private let yields: Bool

    init(yields: Bool = false) {
        self.yields = yields
    }

    func recognizer(_ can: @escaping (Bool) -> Bool) -> UIPanGestureRecognizer {
        self.can = can
        let pan = UIPanGestureRecognizer()
        pan.maximumNumberOfTouches = 1
        pan.delegate = self
        return pan
    }

    func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
        guard let pan = recognizer as? UIPanGestureRecognizer else { return false }
        let speed = pan.velocity(in: pan.view)
        return abs(speed.x) > 2 * abs(speed.y) && can(speed.x > 0)
    }

    func gestureRecognizer(_ recognizer: UIGestureRecognizer,
                           shouldRequireFailureOf other: UIGestureRecognizer) -> Bool
    {
        guard yields else { return false }
        if let inner = other.delegate as? Sideways { return !inner.yields }
        guard let scroll = other.view as? UIScrollView, other === scroll.panGestureRecognizer else { return false }
        return scroll.contentSize.width > scroll.bounds.width + 1
    }
}
