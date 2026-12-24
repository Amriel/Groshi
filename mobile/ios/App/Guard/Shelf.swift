import Foundation
import Security

/// Ознаки, які мусять читатися вже на старті. UserDefaults тут не годяться: до
/// першого розблокування iPhone вони бувають порожні на весь процес, і апка стерла
/// б справжній ключ як на першому запуску.
enum Flag: String, Sendable {
    case installed
    /// Людина ще не сказала, чи підключив її Mac.
    case unanswered
}

/// Зашифрована копія (файл) і позначки її віку (Keychain без біометрії: вони
/// потрібні ДО Face ID і секретів не містять).
protocol Shelf: Sendable {
    func readMarks() throws -> Marks?
    func write(_ marks: Marks) throws
    func eraseMarks() throws
    func loadCopy() -> Data?
    func save(_ copy: Data) throws
    func eraseCopy() throws
    /// Незбережені кошториси й команди без відповіді; порожньо — їх немає.
    func loadDrafts() throws -> Data
    /// Порожнє прибирає файл.
    func save(drafts: Data) throws
    func eraseDrafts() throws
    /// `false` — лише коли ознаки точно немає; не прочиталась — помилка.
    func has(_ flag: Flag) throws -> Bool
    func set(_ flag: Flag, _ on: Bool) throws
}

struct DeviceShelf: Shelf {
    /// Власна тека: атомарний запис кладе тимчасовий файл (`snapshot.bin.sb-…`)
    /// поряд, тож виключення теки з резерву накриває і його.
    let folder: URL
    /// Окремо від копії: ту стирають цілою текою, коли зникли позначки віку, а набране
    /// збій Keychain губити не має.
    let drafts: URL
    let flags: URL
    let scratch: URL
    let service: String

    private var account: String { "groshi-marks-record" }
    private var file: URL { folder.appending(path: "snapshot.bin") }
    private var draftsFile: URL { drafts.appending(path: "drafts.bin") }

    static func standard(service: String) -> DeviceShelf {
        let support = URL.applicationSupportDirectory
        return DeviceShelf(folder: support.appending(path: "copy", directoryHint: .isDirectory),
                           drafts: support.appending(path: "drafts", directoryHint: .isDirectory),
                           flags: support.appending(path: "flags", directoryHint: .isDirectory),
                           scratch: URL.temporaryDirectory, service: service)
    }

    func has(_ flag: Flag) throws -> Bool {
        do {
            _ = try Data(contentsOf: file(flag))
            return true
        } catch CocoaError.fileReadNoSuchFile {
            return false
        }
    }

    func set(_ flag: Flag, _ on: Bool) throws {
        let url = file(flag)
        guard on else { return try remove(url) }
        try FileManager.default.createDirectory(at: flags, withIntermediateDirectories: true,
                                                attributes: [.protectionKey: FileProtectionType.none])
        try exclude(flags)
        // Без захисту файла: ознаку читають і до першого розблокування. Секрету в ній немає.
        try Data(flag.rawValue.utf8).write(to: url, options: [.atomic, .noFileProtection])
        try exclude(url)
        // «Записано» без читання назад не доводить, що наступний запуск її побачить.
        guard try has(flag) else { throw CocoaError(.fileWriteUnknown) }
    }

    private func file(_ flag: Flag) -> URL { flags.appending(path: flag.rawValue) }

    private func remove(_ url: URL) throws {
        do {
            try FileManager.default.removeItem(at: url)
        } catch CocoaError.fileNoSuchFile {}
    }

    func readMarks() throws -> Marks? {
        do {
            return marksFromBytes(bytes: try Keychain.read(service, account, context: nil))
        } catch VaultError.notFound {
            return nil
        }
    }

    func write(_ marks: Marks) throws {
        let data = marksToBytes(marks: marks)
        let value = [kSecValueData as String: data]
        var status = SecItemUpdate(Keychain.query(service, account) as CFDictionary, value as CFDictionary)
        if status == errSecItemNotFound {
            var query = Keychain.query(service, account)
            query[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
            query[kSecValueData as String] = data
            status = SecItemAdd(query as CFDictionary, nil)
        }
        guard status == errSecSuccess else { throw VaultError.os(status) }
    }

    func eraseMarks() throws {
        try Keychain.delete(service, account)
    }

    func loadCopy() -> Data? {
        try? Data(contentsOf: file)
    }

    func save(_ copy: Data) throws {
        try put(copy, file, in: folder)
    }

    /// Немає файла — немає чернеток; не прочитався — помилка: там може бути команда,
    /// про долю якої ще невідомо.
    func loadDrafts() throws -> Data {
        do {
            return try Data(contentsOf: draftsFile)
        } catch CocoaError.fileReadNoSuchFile {
            return Data()
        }
    }

    func save(drafts bytes: Data) throws {
        if bytes.isEmpty { try eraseDrafts() } else { try put(bytes, draftsFile, in: drafts) }
    }

    func eraseDrafts() throws {
        try remove(drafts)
    }

    private func put(_ data: Data, _ file: URL, in folder: URL) throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try exclude(folder)
        try data.write(to: file, options: [.atomic, .completeFileProtection])
        // Атомарний запис підмінює файл, тож ознаку ставимо щоразу.
        try exclude(file)
    }

    /// Уся тека, а не лише копія: вбита посеред запису апка лишає поряд
    /// тимчасовий файл.
    func eraseCopy() throws {
        try remove(folder)
        // Тимчасову теку чистимо про запас. На macOS атомарний запис тимчасового там не
        // лишає, на iPhone не перевірено; у найгіршому разі це шифротекст, ключ до якого
        // стерто. Тому файл, який не дався, не лишає апку назавжди на «Не все стерлося».
        let left = try? FileManager.default.contentsOfDirectory(at: scratch, includingPropertiesForKeys: nil)
        for url in left ?? [] { try? FileManager.default.removeItem(at: url) }
    }

    private func exclude(_ url: URL) throws {
        var url = url
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try url.setResourceValues(values)
    }
}
