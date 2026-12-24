import SwiftUI

/// Відкрита шторка. Живе в `AppModel`, тож замикання забуває її разом з даними.
struct SheetContent {
    let id: String
    /// Задана висота — для вмісту, який сам її не має (камера).
    var height: CGFloat?
    /// Низ шторки з полями: стоїть над клавіатурою, поки вміст гортається.
    var foot: (@MainActor () -> AnyView)?
    let view: @MainActor () -> AnyView
}

extension AppModel {
    func present<V: View>(_ id: String, height: CGFloat? = nil, @ViewBuilder _ view: @escaping @MainActor () -> V) {
        sheet = SheetContent(id: id, height: height) { AnyView(view()) }
    }

    /// Шторка з полями введення.
    func presentForm<V: View, F: View>(_ id: String, @ViewBuilder _ view: @escaping @MainActor () -> V,
                                       @ViewBuilder foot: @escaping @MainActor () -> F)
    {
        sheet = SheetContent(id: id, foot: { AnyView(foot()) }) { AnyView(view()) }
    }

    func closeSheet() {
        sheet = nil
    }
}

/// Власна шторка в тій самій ієрархії: системна при замиканні ще їхала б
/// з екрана з сумами, а в iOS 26+ вона скляна. Зникає без анімації.
struct SheetFrame: View {
    let content: SheetContent
    let close: () -> Void
    @Environment(\.accessibilityReduceMotion) private var still
    @Environment(\.rehearsal) private var rehearsal
    @State private var up = false
    @State private var drag: CGFloat = 0
    @State private var tall: CGFloat = 0

    private var shape: UnevenRoundedRectangle {
        UnevenRoundedRectangle(topLeadingRadius: 26, topTrailingRadius: 26)
    }

    var body: some View {
        GeometryReader { space in
            ZStack(alignment: .bottom) {
                Theme.scrim
                    .ignoresSafeArea()
                    .onTapGesture(perform: close)
                    .accessibilityHidden(true)
                VStack(spacing: 0) {
                    Capsule()
                        .fill(Theme.surface3)
                        .frame(width: 36, height: 5)
                        .padding(.top, 10)
                        .padding(.bottom, 14)
                        .frame(maxWidth: .infinity)
                        .contentShape(Rectangle())
                        .gesture(pull)
                        .accessibilityHidden(true)
                    body(of: content)
                }
                .mask { shape.ignoresSafeArea(edges: .bottom) }
                .background { shape.fill(Theme.surface).ignoresSafeArea(edges: .bottom) }
                .accessibilityElement(children: .contain)
                .accessibilityAddTraits(.isModal)
                .accessibilityAction(.escape, close)
                .offset(y: drag + (up || still ? 0 : 40))
                .opacity(up || still ? 1 : 0)
                // Над клавіатурою місця мало: там шторка бере його майже все.
                .frame(maxHeight: space.size.height * (space.size.height < 480 ? 0.98 : 0.88), alignment: .bottom)
            }
        }
        .onAppear {
            withAnimation(.snappy(duration: 0.22)) { up = true }
        }
    }

    @ViewBuilder private func body(of content: SheetContent) -> some View {
        if let foot = content.foot {
            // Завжди той самий `ScrollView`: `ViewThatFits` із появою клавіатури перейшов би на
            // іншу гілку, і поле втратило б курсор посеред слова.
            FieldScroll {
                content.view()
                    .padding(.horizontal, 16)
                    .padding(.bottom, 12)
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { tall = $0 }
            }
            .scrollBounceBehavior(.basedOnSize)
            .frame(maxHeight: tall)
            foot()
                .padding(EdgeInsets(top: 8, leading: 16, bottom: 12, trailing: 16))
                .overlay(alignment: .top) { Rule() }
        } else if let height = content.height {
            inner(content).frame(maxHeight: height)
        } else {
            ViewThatFits(in: .vertical) {
                inner(content).fixedSize(horizontal: false, vertical: true).contentShape(Rectangle()).gesture(pull)
                ScrollView { inner(content) }
                    .scrollIndicators(.hidden)
                    .defaultScrollAnchor(rehearsal.scrollEnd ? .bottom : nil)
                    .ignoresSafeArea(edges: .bottom)
            }
        }
    }

    private func inner(_ content: SheetContent) -> some View {
        content.view()
            .padding(.horizontal, 16)
            .padding(.bottom, 28)
    }

    private var pull: some Gesture {
        DragGesture(minimumDistance: 10, coordinateSpace: .global)
            .onChanged { drag = max(0, $0.translation.height) }
            .onEnded { value in
                if value.translation.height > 80 {
                    close()
                } else {
                    withAnimation(still ? nil : .snappy) { drag = 0 }
                }
            }
    }
}
