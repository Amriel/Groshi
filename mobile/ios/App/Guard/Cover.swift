import UIKit

/// iOS зберігає на диск картинку для перемикача апок. Заставка окремим вікном
/// вище за сповіщення мусить стати на місце синхронно, ще до того знімка, тому без
/// `scenePhase` і без анімацій.
@MainActor
final class Cover: NSObject {
    static let shared = Cover()
    private var windows: [ObjectIdentifier: UIWindow] = [:]
    /// Тема апки; заставка в перемикачі має бути в ній же.
    var style = UIUserInterfaceStyle.unspecified {
        didSet { windows.values.forEach { $0.overrideUserInterfaceStyle = style } }
    }

    func install() {
        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(prepare(_:)), name: UIScene.willConnectNotification, object: nil)
        center.addObserver(self, selector: #selector(hideScene(_:)), name: UIScene.didActivateNotification, object: nil)
        center.addObserver(self, selector: #selector(showScene(_:)), name: UIScene.willDeactivateNotification, object: nil)
        center.addObserver(self, selector: #selector(showAll), name: UIApplication.willResignActiveNotification, object: nil)
        center.addObserver(self, selector: #selector(hideAll), name: UIApplication.didBecomeActiveNotification, object: nil)
    }

    private func window(for object: Any?) -> UIWindow? {
        guard let scene = object as? UIWindowScene else { return nil }
        if let window = windows[ObjectIdentifier(scene)] { return window }
        let window = UIWindow(windowScene: scene)
        window.windowLevel = .alert + 1
        window.rootViewController = CoverController()
        window.isHidden = true
        window.overrideUserInterfaceStyle = style
        windows[ObjectIdentifier(scene)] = window
        return window
    }

    private func show(_ window: UIWindow?) {
        window?.isHidden = false
        window?.layoutIfNeeded()
        CATransaction.flush()
    }

    @objc private func prepare(_ note: Notification) {
        _ = window(for: note.object)
    }

    @objc private func showScene(_ note: Notification) {
        show(window(for: note.object))
    }

    @objc private func hideScene(_ note: Notification) {
        window(for: note.object)?.isHidden = true
    }

    @objc private func showAll() {
        for scene in UIApplication.shared.connectedScenes {
            show(window(for: scene))
        }
    }

    @objc private func hideAll() {
        for window in windows.values {
            window.isHidden = true
        }
    }
}

private final class CoverController: UIViewController {
    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = Theme.ui(.bg)
        let icon = UIImageView(image: UIImage(systemName: "lock.fill"))
        icon.tintColor = Theme.ui(.textMute)
        icon.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(icon)
        NSLayoutConstraint.activate([
            icon.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            icon.centerYAnchor.constraint(equalTo: view.centerYAnchor),
        ])
    }
}
