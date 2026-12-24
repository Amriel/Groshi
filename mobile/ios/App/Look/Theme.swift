import SwiftUI
import UIKit

struct Shade: Equatable {
    let rgb: UInt32
    var alpha: Double = 1

    var ui: UIColor {
        UIColor(red: Double((rgb >> 16) & 0xFF) / 255, green: Double((rgb >> 8) & 0xFF) / 255,
                blue: Double(rgb & 0xFF) / 255, alpha: alpha)
    }
}

/// Назви — ті самі, що змінні прототипу: тест звіряє їх з файлом.
enum Token: String, CaseIterable {
    case bg, surface, surface2 = "surface-2", surface3 = "surface-3", border
    case text, textDim = "text-dim", textMute = "text-mute"
    case accent, accentContrast = "accent-contrast", accentInk = "accent-ink"
    case success, warn, danger, scrim, axis
    case s1, s2, s3, s4, s5, s6, s7, s8, s9
    /// Кружок перемикача: у прототипі він білий в обох темах.
    case knob
}

enum Theme {
    private static let dark: [Token: Shade] = [
        .bg: Shade(rgb: 0x0A0A0B), .surface: Shade(rgb: 0x151517), .surface2: Shade(rgb: 0x1E1E21),
        .surface3: Shade(rgb: 0x28282C), .border: Shade(rgb: 0xFFFFFF, alpha: 0.08),
        .text: Shade(rgb: 0xF5F5F7), .textDim: Shade(rgb: 0xA1A1A6), .textMute: Shade(rgb: 0x939398),
        .accent: Shade(rgb: 0xC9F24B), .accentContrast: Shade(rgb: 0x16200A), .accentInk: Shade(rgb: 0xC9F24B),
        .success: Shade(rgb: 0x34D399), .warn: Shade(rgb: 0xFBBF3C), .danger: Shade(rgb: 0xFF6B6B),
        .scrim: Shade(rgb: 0x000000, alpha: 0.6), .axis: Shade(rgb: 0xFFFFFF, alpha: 0.2),
        .s1: Shade(rgb: 0x3987E5), .s2: Shade(rgb: 0xD95926), .s3: Shade(rgb: 0x199E70),
        .s4: Shade(rgb: 0xC98500), .s5: Shade(rgb: 0xD55181), .s6: Shade(rgb: 0x008300),
        .s7: Shade(rgb: 0x9085E9), .s8: Shade(rgb: 0xE66767), .s9: Shade(rgb: 0x6B6B73),
        .knob: Shade(rgb: 0xFFFFFF),
    ]

    /// Решта у світлій темі успадковується від темної, як у CSS.
    private static let light: [Token: Shade] = [
        .bg: Shade(rgb: 0xF2F2F7), .surface: Shade(rgb: 0xFFFFFF), .surface2: Shade(rgb: 0xF5F5F7),
        .surface3: Shade(rgb: 0xE8E8ED), .border: Shade(rgb: 0x000000, alpha: 0.08),
        .text: Shade(rgb: 0x1D1D1F), .textDim: Shade(rgb: 0x48484A), .textMute: Shade(rgb: 0x67676C),
        .accent: Shade(rgb: 0xB7E03A), .accentInk: Shade(rgb: 0x3F5E00), .success: Shade(rgb: 0x0A744C),
        .warn: Shade(rgb: 0x915C00), .danger: Shade(rgb: 0xB83232),
        .scrim: Shade(rgb: 0x000000, alpha: 0.32), .axis: Shade(rgb: 0x000000, alpha: 0.24),
        .s1: Shade(rgb: 0x2A78D6), .s2: Shade(rgb: 0xEB6834), .s7: Shade(rgb: 0x4A3AA7), .s8: Shade(rgb: 0xE34948),
    ]

    static func shade(_ token: Token, dark isDark: Bool) -> Shade {
        (isDark ? nil : light[token]) ?? dark[token]!
    }

    static func ui(_ token: Token) -> UIColor {
        let day = shade(token, dark: false).ui
        let night = shade(token, dark: true).ui
        return UIColor { $0.userInterfaceStyle == .dark ? night : day }
    }

    static func color(_ token: Token) -> Color { Color(uiColor: ui(token)) }

    static let bg = color(.bg)
    static let surface = color(.surface)
    static let surface2 = color(.surface2)
    static let surface3 = color(.surface3)
    static let border = color(.border)
    static let text = color(.text)
    static let textDim = color(.textDim)
    static let textMute = color(.textMute)
    static let accent = color(.accent)
    static let accentContrast = color(.accentContrast)
    static let accentInk = color(.accentInk)
    static let success = color(.success)
    static let warn = color(.warn)
    static let danger = color(.danger)
    static let scrim = color(.scrim)
    static let axis = color(.axis)
    static let knob = color(.knob)

    /// Номер кольору 1…9 з моста; незнайомий — приглушений.
    static func slotToken(_ slot: UInt8) -> Token {
        let all: [Token] = [.s1, .s2, .s3, .s4, .s5, .s6, .s7, .s8, .s9]
        let index = Int(slot) - 1
        return all.indices.contains(index) ? all[index] : .textMute
    }

    static func slot(_ slot: UInt8) -> Color { color(slotToken(slot)) }
}

/// Тема з налаштувань апки.
enum ThemeChoice: String, CaseIterable {
    case system, light, dark

    var title: String {
        switch self {
        case .system: "Як у системі"
        case .light: "Світла"
        case .dark: "Темна"
        }
    }

    var style: UIUserInterfaceStyle {
        switch self {
        case .system: .unspecified
        case .light: .light
        case .dark: .dark
        }
    }

    /// На всі вікна, і на заставку теж: `preferredColorScheme` її не зачіпає.
    @MainActor
    func apply() {
        Cover.shared.style = style
        for case let scene as UIWindowScene in UIApplication.shared.connectedScenes {
            for window in scene.windows { window.overrideUserInterfaceStyle = style }
        }
    }
}
