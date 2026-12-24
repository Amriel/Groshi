import SwiftUI

/// «До кінця місяця»: скільки ще піде; усі числа порахував міст.
struct ForecastBlock: View {
    let forecast: ForecastCard

    var body: some View {
        Block(title: "До кінця місяця", note: forecast.hint) {
            Card(padding: 16) {
                VStack(alignment: .leading, spacing: 8) {
                    VStack(alignment: .leading, spacing: 0) {
                        SumText(forecast.rest).font(.title.weight(.bold)).foregroundStyle(Theme.text)
                        Text(verbatim: "ще піде до кінця місяця")
                            .font(.footnote)
                            .foregroundStyle(Theme.textMute)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    .accessibilityElement(children: .combine)
                    GeometryReader { space in
                        ZStack(alignment: .leading) {
                            Capsule().fill(Theme.surface3)
                            Capsule().fill(Theme.text).frame(width: space.size.width * forecast.fill)
                        }
                    }
                    .frame(height: 10)
                    .accessibilityHidden(true)
                    PhraseText(forecast.spent).font(.footnote).foregroundStyle(Theme.textMute)
                    PhraseText(forecast.total).font(.footnote.weight(.semibold)).foregroundStyle(Theme.text)
                    if let trend = forecast.trend {
                        Flow(across: 6) {
                            Text(verbatim: trend.text)
                                .monospacedDigit()
                                .modifier(Toned(tone: trend.tone))
                            PhraseText(trend.tail).foregroundStyle(Theme.textMute)
                        }
                        .font(.footnote)
                        .accessibilityElement(children: .combine)
                    }
                }
            }
        }
    }
}
