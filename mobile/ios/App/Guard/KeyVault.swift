import Foundation
import LocalAuthentication
import Security

/// Блок ключів. Слабшого запасного режиму на телефоні немає навмисно.
protocol Vault: Sendable {
    func save(_ keys: Data) throws
    func open(reason: String) async throws -> Data
    /// `nil` — Keychain не відповів.
    func exists() -> Bool?
    func erase() throws
}

enum VaultError: Error, Equatable {
    case cancelled
    case notFound
    case os(OSStatus)
    /// Запис створено, але система віддає його без Face ID.
    case unguarded
    case face(LAError.Code)
}

/// Спільні звертання до Keychain для ключа й позначок.
enum Keychain {
    static func query(_ service: String, _ account: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
    }

    static func delete(_ service: String, _ account: String) throws {
        let status = SecItemDelete(query(service, account) as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else { throw VaultError.os(status) }
    }

    static func read(_ service: String, _ account: String, context: LAContext?) throws -> Data {
        var query = query(service, account)
        query[kSecReturnData as String] = true
        if let context { query[kSecUseAuthenticationContext as String] = context }
        var out: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &out)
        switch status {
        case errSecSuccess:
            guard let data = out as? Data else { throw VaultError.os(errSecDecode) }
            return data
        case errSecUserCanceled: throw VaultError.cancelled
        case errSecItemNotFound: throw VaultError.notFound
        default: throw VaultError.os(status)
        }
    }

    /// Наявність без запиту Face ID. `nil` — Keychain не зміг відповісти.
    static func presence(_ service: String, _ account: String) -> Bool? {
        let context = LAContext()
        context.interactionNotAllowed = true
        var query = query(service, account)
        query[kSecReturnAttributes as String] = true
        query[kSecUseAuthenticationContext as String] = context
        var out: CFTypeRef?
        switch SecItemCopyMatching(query as CFDictionary, &out) {
        case errSecSuccess, errSecInteractionNotAllowed: return true
        case errSecItemNotFound: return false
        default: return nil
        }
    }
}

struct KeyVault: Vault {
    let service: String

    // StaticString лежить у бінарнику цілим рядком: перевірка збірки шукає байти,
    // а короткий звичайний літерал оптимізатор ховає в інструкції.
    private static let accountName: StaticString = "groshi-keys-record"
    private var account: String { "\(Self.accountName)" }
    #if targetEnvironment(simulator)
    /// Лише симулятор: запис із біометрією там може не створитися.
    private static let weakName: StaticString = "groshi-keys-record-weak-simulator"
    private var weakAccount: String { "\(Self.weakName)" }
    #endif

    func save(_ keys: Data) throws {
        try erase()
        var error: Unmanaged<CFError>?
        guard let access = SecAccessControlCreateWithFlags(
            nil, kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly, .biometryCurrentSet, &error)
        else {
            let code = error.map { CFErrorGetCode($0.takeRetainedValue()) }
            throw VaultError.os(code.map { OSStatus(truncatingIfNeeded: $0) } ?? errSecParam)
        }
        var query = Keychain.query(service, account)
        query[kSecAttrAccessControl as String] = access
        query[kSecValueData as String] = keys
        let status = SecItemAdd(query as CFDictionary, nil)
        if status == errSecSuccess {
            #if !targetEnvironment(simulator)
            // Не віримо самому «успіху»: симулятор приймає такий запис і віддає його
            // без запиту. На телефоні ключ без справжнього захисту не лишаємо.
            switch statusWithoutFace() {
            case errSecInteractionNotAllowed, errSecAuthFailed: break
            case errSecSuccess:
                try erase()
                throw VaultError.unguarded
            case let odd:
                try erase()
                throw VaultError.os(odd)
            }
            #endif
            return
        }
        #if targetEnvironment(simulator)
        var weak = Keychain.query(service, weakAccount)
        weak[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        weak[kSecValueData as String] = keys
        let fallback = SecItemAdd(weak as CFDictionary, nil)
        guard fallback == errSecSuccess else { throw VaultError.os(fallback) }
        #else
        throw VaultError.os(status)
        #endif
    }

    /// Запит Face ID окремо від читання: Keychain на всі відмови каже одне «не вдалося»,
    /// а людині треба знати, чи обличчя не впізнано, чи Face ID заблоковано. Захищає
    /// ключ усе одно Keychain: без цього контексту він запис не віддасть.
    func open(reason: String) async throws -> Data {
        let context = LAContext()
        context.localizedFallbackTitle = ""
        defer { context.invalidate() }
        do {
            // Замикання скасовує задачу й прибирає запит обличчя з екрана.
            let passed = try await withTaskCancellationHandler {
                try await context.evaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, localizedReason: reason)
            } onCancel: {
                context.invalidate()
            }
            guard passed else { throw VaultError.face(.authenticationFailed) }
        } catch let error as LAError {
            switch error.code {
            case .userCancel, .appCancel, .systemCancel: throw VaultError.cancelled
            default: throw Task.isCancelled ? VaultError.cancelled : VaultError.face(error.code)
            }
        }
        // Поки тривав запит, апку могли замкнути: ключ тоді не читаємо.
        try Task.checkCancellation()
        #if targetEnvironment(simulator)
        if Keychain.presence(service, weakAccount) == true {
            return try Keychain.read(service, weakAccount, context: nil)
        }
        #endif
        return try Keychain.read(service, account, context: context)
    }

    #if !targetEnvironment(simulator)
    /// Що каже Keychain на спробу взяти ключ без Face ID. Успіх тут — погана новина.
    private func statusWithoutFace() -> OSStatus {
        let context = LAContext()
        context.interactionNotAllowed = true
        do {
            _ = try Keychain.read(service, account, context: context)
            return errSecSuccess
        } catch VaultError.os(let status) {
            return status
        } catch VaultError.notFound {
            return errSecItemNotFound
        } catch {
            return errSecInternalError
        }
    }
    #endif

    func exists() -> Bool? {
        #if targetEnvironment(simulator)
        if Keychain.presence(service, weakAccount) == true { return true }
        #endif
        return Keychain.presence(service, account)
    }

    func erase() throws {
        try Keychain.delete(service, account)
        #if targetEnvironment(simulator)
        try Keychain.delete(service, weakAccount)
        #endif
    }
}
