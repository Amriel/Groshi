import Foundation

/// Виклики Rust. Блокують потік, тому кличуться лише поза головним.
protocol MacLink: Sendable {
    func pair(qr: String, events: any PairEvents) throws
    func unlock(keys: Data) throws -> any PhoneProtocol
}

struct RustMacLink: MacLink {
    /// Свій порт у кожної збірки: чужий QR не дістається навіть до Mac.
    let port: UInt16

    func pair(qr: String, events: any PairEvents) throws {
        try Groshi.pair(qr: qr, port: port, events: events)
    }

    func unlock(keys: Data) throws -> any PhoneProtocol {
        try Phone.unlock(keys: keys)
    }
}

/// Відповіді Rust під час підключення. `save` кладе ключ і позначки.
final class PairingEvents: PairEvents, @unchecked Sendable {
    private let onCode: @Sendable (String) -> Void
    private let save: @Sendable (Data) throws -> Void
    private let lock = NSLock()
    private var error: Error?
    private var shown = false

    init(save: @escaping @Sendable (Data) throws -> Void, onCode: @escaping @Sendable (String) -> Void) {
        self.save = save
        self.onCode = onCode
    }

    /// Чому не збереглося: Rust знає лише «ні».
    var failure: Error? {
        lock.withLock { error }
    }

    /// Mac відповів: далі обрив — уже не «недоступний».
    var reached: Bool {
        lock.withLock { shown }
    }

    func showCode(code: String) {
        lock.withLock { shown = true }
        onCode(code.count == 6 ? "\(code.prefix(3)) \(code.suffix(3))" : code)
    }

    func store(keys: Data) -> Bool {
        do {
            try save(keys)
            return true
        } catch {
            lock.withLock { self.error = error }
            return false
        }
    }
}

/// Виклики Rust і Keychain блокують потік, тому не на головному.
func offMain<T: Sendable>(_ work: @escaping @Sendable () throws -> T) async -> Result<T, Error> {
    await withCheckedContinuation { continuation in
        DispatchQueue.global(qos: .userInitiated).async {
            continuation.resume(returning: Result(catching: work))
        }
    }
}
