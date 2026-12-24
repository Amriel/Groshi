import SwiftUI

private struct Wide: View {
    let configuration: ButtonStyle.Configuration
    let ink: Color
    let fill: Color

    var body: some View {
        configuration.label
            .font(.headline)
            .multilineTextAlignment(.center)
            .foregroundStyle(ink)
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity, minHeight: 50)
            .background(fill, in: RoundedRectangle(cornerRadius: 14))
            .contentShape(Rectangle())
            .opacity(configuration.isPressed ? 0.7 : 1)
    }
}

struct Main: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        Wide(configuration: configuration, ink: Theme.accentContrast, fill: Theme.accent)
    }
}

struct Quiet: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        Wide(configuration: configuration, ink: Theme.text, fill: Theme.surface3)
    }
}

struct Danger: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        Wide(configuration: configuration, ink: Theme.danger, fill: .clear)
    }
}

/// Вимкнена кнопка сама знає свій колір: `.plain` зробив би її ледь видною.
struct Steady: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.opacity(configuration.isPressed ? 0.7 : 1)
    }
}

/// Натиснутий рядок темнішає, як у прототипі.
struct RowPress: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.background(configuration.isPressed ? Theme.surface2 : .clear)
    }
}
