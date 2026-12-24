import SwiftUI
import UIKit

@main
struct GroshiApp: App {
    @UIApplicationDelegateAdaptor(Delegate.self) private var delegate
    @State private var model: AppModel?

    init() {
        // До появи першої сцени, інакше її заставка не створиться.
        Cover.shared.install()
        #if DEBUG
        // Тести живуть усередині апки: справжні сховище й Face ID тоді не чіпаємо.
        if ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] != nil { return }
        #endif
        #if targetEnvironment(simulator)
        // Показ на штучних даних: справжні замок і сховища не запускаються.
        if Demo.current != nil { return }
        #endif
        _model = State(initialValue: .device())
    }

    var body: some Scene {
        WindowGroup {
            #if targetEnvironment(simulator)
            if let rehearsal = Demo.current {
                DemoRoot(demo: rehearsal)
            } else {
                real
            }
            #else
            real
            #endif
        }
    }
}

extension GroshiApp {
    @ViewBuilder fileprivate var real: some View {
        if let model {
            RootView(model: model)
        } else {
            Theme.bg
        }
    }
}

private final class Delegate: NSObject, UIApplicationDelegate {
    /// Стороння клавіатура бачила б усе набране.
    func application(_ application: UIApplication,
                     shouldAllowExtensionPointIdentifier identifier: UIApplication.ExtensionPointIdentifier) -> Bool
    {
        false
    }
}

struct RootView: View {
    let model: AppModel

    var body: some View {
        AppView(model: model)
            // Замикаємо на фоні й за простоєм, а не на кожну неактивність: запит
            // Face ID і камери теж роблять апку неактивною.
            .onReceive(NotificationCenter.default.publisher(for: UIApplication.didEnterBackgroundNotification)) { _ in
                model.lock()
            }
            .onReceive(NotificationCenter.default.publisher(for: UIApplication.willResignActiveNotification)) { _ in
                model.resigned()
            }
            .onReceive(NotificationCenter.default.publisher(for: UIApplication.didBecomeActiveNotification)) { _ in
                model.lockIfIdle()
                Task { await model.activated() }
            }
            .task {
                // Сповіщення про перший запуск могло пройти до підписки.
                if UIApplication.shared.applicationState == .active { await model.activated() }
            }
    }
}

/// Екран за станом і шторка над ним, в одній ієрархії.
struct AppView: View {
    let model: AppModel

    var body: some View {
        ZStack {
            screen.accessibilityHidden(model.sheet != nil)
            if let sheet = model.sheet {
                SheetFrame(content: sheet) { model.closeSheet() }.id(sheet.id)
            }
        }
        // Над шторкою теж: інакше довге читання під нею замкнуло б апку.
        .gesture(TouchWatch { model.touched() })
        .onReceive(NotificationCenter.default.publisher(for: UIAccessibility.elementFocusedNotification)) { _ in
            // VoiceOver дотиків не дає.
            model.touched()
        }
        .environment(model)
        .environment(\.hideSums, model.hideSums)
        .tint(Theme.accentInk)
        .onChange(of: model.theme, initial: true) { model.theme.apply() }
    }

    @ViewBuilder private var screen: some View {
        switch model.stage {
        case .unpaired, .pairing, .confirm: PairScreen(model: model)
        case .locked: LockScreen(model: model)
        case .open: OpenScreen(model: model)
        case .gone(let reason): GoneScreen(model: model, reason: reason)
        }
    }
}

extension AppModel {
    /// Зі справжніми сховищами цього пристрою.
    static func device() -> AppModel {
        let service = Bundle.main.bundleIdentifier ?? "ua.groshi.phone"
        let port = (Bundle.main.object(forInfoDictionaryKey: "GroshiPort") as? String).flatMap(UInt16.init) ?? 0
        return AppModel(vault: KeyVault(service: service), shelf: DeviceShelf.standard(service: service),
                        link: RustMacLink(port: port), defaults: .standard, clock: .device(),
                        keepAwake: { UIApplication.shared.isIdleTimerDisabled = $0 })
    }
}

extension AppClock {
    static func device() -> AppClock {
        var shift: Int64 = 0
        #if DEBUG
        // Лише настінний час: так перевіряється строк копії.
        let flag: StaticString = "-groshi-shift"
        let arguments = ProcessInfo.processInfo.arguments
        if let at = arguments.firstIndex(of: "\(flag)"), at + 1 < arguments.count {
            shift = Int64(arguments[at + 1]) ?? 0
        }
        #endif
        let offset = shift
        let start = ContinuousClock.now
        return AppClock(wall: { Int64(Date().timeIntervalSince1970) + offset },
                        mono: { ContinuousClock.now - start },
                        sleep: { try await Task.sleep(for: $0, clock: .continuous) })
    }
}
