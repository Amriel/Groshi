import SwiftUI

/// Вкладка на екрані й сусідня, поки її тягнуть. Окремий обʼєкт, а не `@State`
/// екрана: інакше кожен крок пальця перераховував би весь «Огляд».
@MainActor @Observable
final class Pager {
    private(set) var tab: Tab
    /// Сусідня вкладка: є лише під час руху.
    private(set) var aside: Tab?
    private(set) var shift: CGFloat = 0
    @ObservationIgnored var width: CGFloat = 0
    @ObservationIgnored var still = false
    /// Куди доїжджаємо після відпускання.
    private var goal: Tab?
    /// Росте з кожним рухом: завершення попереднього вже зайве.
    @ObservationIgnored private var turn = 0

    init(_ tab: Tab) {
        self.tab = tab
    }

    /// Позначка панелі: міняється, щойно палець відпущено, а не після доїзду.
    var lit: Tab { goal ?? tab }

    /// Дотик до панелі.
    func pick(_ next: Tab) {
        turn += 1
        (tab, aside, shift, goal) = (next, nil, 0, nil)
    }

    /// Сусід із того боку, звідки він заїде: палець праворуч — попередня вкладка.
    func next(right: Bool) -> Tab? {
        let all = Tab.allCases
        guard let at = all.firstIndex(of: lit) else { return nil }
        let index = at + (right ? -1 : 1)
        return all.indices.contains(index) ? all[index] : nil
    }

    func begin(right: Bool) {
        // Другий швидкий рух починається з вкладки, до якої ще доїжджаємо.
        pick(lit)
        aside = next(right: right)
    }

    func move(_ x: CGFloat) {
        guard aside != nil, !still else { return }
        // Назад за початок не тягнеться: з того боку сусіда не намальовано.
        shift = side < 0 ? min(max(x, 0), width) : max(min(x, 0), -width)
    }

    func end(_ x: CGFloat, speed: CGFloat) {
        guard let aside else { return }
        let way: CGFloat = side < 0 ? 1 : -1
        // Швидкий рух гортає, хоч який короткий, а різкий назад — скасовує.
        let flick = speed * way
        let there = flick > 250 || (flick > -250 && x * way > width * 0.4)
        guard !still, width > 0 else {
            pick(there ? aside : tab)
            return
        }
        goal = there ? aside : tab
        turn += 1
        let mine = turn
        withAnimation(.snappy(duration: 0.24)) {
            shift = there ? way * width : 0
        } completion: { [weak self] in
            guard let self, self.turn == mine, let goal = self.goal else { return }
            self.pick(goal)
        }
    }

    /// Де стоїть вкладка зараз.
    func place(_ shown: Tab) -> CGFloat {
        shown == tab ? shift : shift + side * width
    }

    /// З якого боку сусід: −1 ліворуч, 1 праворуч.
    private var side: CGFloat {
        guard let aside, let there = Tab.allCases.firstIndex(of: aside),
              let here = Tab.allCases.firstIndex(of: tab) else { return 1 }
        return there < here ? -1 : 1
    }
}

/// Читає зсув сам, щоб за пальцем рухався шар, а не перераховувався екран.
struct Paged: ViewModifier {
    let pager: Pager
    let tab: Tab

    func body(content: Content) -> some View {
        content.offset(x: pager.place(tab))
    }
}
