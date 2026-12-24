import SwiftUI
import UIKit

/// Палець, що затримався на графіку. Не `DragGesture` з тієї ж причини, що й
/// `SideSwipe`: він забрав би гортання. Довге натискання швидкий рух пропускає, а
/// коли почалося — саме не дає сторінці й вкладкам поїхати.
struct Scrub: UIGestureRecognizerRepresentable {
    /// Відступ від лівого краю графіка; `nil` — палець прибрали.
    let move: (CGFloat?) -> Void

    func makeUIGestureRecognizer(context: Context) -> UILongPressGestureRecognizer {
        let press = UILongPressGestureRecognizer()
        press.minimumPressDuration = 0.15
        return press
    }

    func handleUIGestureRecognizerAction(_ press: UILongPressGestureRecognizer, context: Context) {
        switch press.state {
        case .began, .changed: move(context.converter.localLocation.x)
        default: move(nil)
        }
    }

    /// Найближча точка лінії до пальця; за краєм — крайня.
    static func index(at x: CGFloat, width: CGFloat, count: Int) -> Int {
        guard count > 1, width > 0 else { return 0 }
        let share = min(1, max(0, x / width))
        return Int((share * CGFloat(count - 1)).rounded())
    }
}
