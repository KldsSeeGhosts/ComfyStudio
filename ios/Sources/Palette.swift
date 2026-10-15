import SwiftUI
import UIKit

// MARK: - Palette (design spec section 2)

/// Dynamic colors matching the design spec tokens. Light/dark + high contrast variants.
enum Palette {
    static func color(light: String, dark: String, lightHC: String? = nil, darkHC: String? = nil) -> Color {
        Color(uiColor: UIColor { traits in
            let highContrast = traits.accessibilityContrast == .high
            var hex: String
            if traits.userInterfaceStyle == .dark {
                hex = (highContrast && darkHC != nil) ? darkHC! : dark
            } else {
                hex = (highContrast && lightHC != nil) ? lightHC! : light
            }
            return UIColor(hex: hex) ?? .black
        })
    }

    static let parchment = color(light: "#F2EFE7", dark: "#1E1D1B")
    static let linen = color(light: "#E9E5DA", dark: "#272522")
    static let vellum = color(light: "#FBFAF6", dark: "#2A2825")
    static let lift = color(light: "#FFFFFF", dark: "#34312D")
    static let ink = color(light: "#1B1A17", dark: "#F1EDE3")
    static let ink2 = color(light: "#4F4B43", dark: "#C6C0B2")
    static let ink3 = color(light: "#6E6959", dark: "#938D7F", lightHC: "#4F4B43", darkHC: "#C6C0B2")
    static let inkOff = color(light: "#AAA28E", dark: "#5E594F")
    static let clay = color(light: "#B5583A", dark: "#B5583A")
    static let clayPressed = color(light: "#A04B30", dark: "#C4673F")
    static let clayText = color(light: "#9A4529", dark: "#E8906A", lightHC: "#7D3A22", darkHC: "#F2A07E")
    static let clayWash = color(light: "#EADBCF", dark: "#3B2B23")
    static let spark = color(light: "#C8643C", dark: "#C8643C")
    static let rule = color(light: "#E2DDD0", dark: "#37342E", lightHC: "#C9C1AE", darkHC: "#4B473F")
    static let ruleStrong = color(light: "#C9C1AE", dark: "#4B473F")
    static let ok = color(light: "#3E7B52", dark: "#72BD8C")
    static let warn = color(light: "#8F5E10", dark: "#DBA84A")
    static let warnWash = color(light: "#F3E6C8", dark: "#352B19")
    static let warnInk = color(light: "#4A3608", dark: "#F0DBA8")
    static let fault = color(light: "#A82E2A", dark: "#EC7A74")
    static let well = color(light: "#2C2C2C", dark: "#141414")
    static let onWell = color(light: "#F2F2F2", dark: "#F2F2F2")
    static let onWellDim = color(light: "#BDBDBD", dark: "#BDBDBD")
    static let tagGeneral = color(light: "#3F6EA3", dark: "#8FB4E3")
    static let tagCopyright = color(light: "#86509A", dark: "#C79AD6")
}

extension UIColor {
    /// Parses #RRGGBB into a UIColor.
    convenience init?(hex: String) {
        var text = hex.trimmingCharacters(in: .whitespaces)
        if text.hasPrefix("#") { text.removeFirst() }
        guard text.count == 6, let value = UInt32(text, radix: 16) else { return nil }
        self.init(red: CGFloat((value >> 16) & 0xFF) / 255,
                  green: CGFloat((value >> 8) & 0xFF) / 255,
                  blue: CGFloat(value & 0xFF) / 255, alpha: 1)
    }
}

// MARK: - Typography (design spec section 3)

extension Font {
    /// Display serif. The spec bundles Newsreader Medium; the sanctioned fallback is New York.
    static func display(_ size: CGFloat, relativeTo style: TextStyle) -> Font {
        .system(size: size, weight: .medium, design: .serif)
    }

    static var displayL: Font { .display(34, relativeTo: .largeTitle) }
    static var displayM: Font { .display(24, relativeTo: .title2) }
    static var numeric: Font { .body.monospacedDigit() }
    static var technical: Font { .body.monospaced() }
}

// MARK: - Motion tokens (design spec section 5.7)

enum Motion {
    static let fast: TimeInterval = 0.12
    static let ui: TimeInterval = 0.22
    static let reveal: TimeInterval = 0.32
    static let settle: TimeInterval = 0.42
    static let easeOut = Animation.timingCurve(0.16, 1, 0.3, 1, duration: 0.42)
    static let snappy = Animation.snappy(duration: 0.25)
    static let smooth = Animation.smooth(duration: 0.32)
    static let linear = Animation.linear(duration: 0.2)
}

// MARK: - Root view (design spec sections 2.2, 4.1)

struct RootModifier: ViewModifier {
    func body(content: Content) -> some View {
        content
            .tint(Palette.clayText)
            .foregroundStyle(Palette.ink)
            .background(Palette.parchment)
            .scrollContentBackground(.hidden)
    }
}

extension View {
    func studioRoot() -> some View { modifier(RootModifier()) }
}

/// Section label above cards: .subheadline.semibold, Ink2, sentence case.
struct SectionLabel: View {
    let text: String
    var count: String?

    var body: some View {
        HStack(spacing: 6) {
            Text(text).font(.subheadline.weight(.semibold)).foregroundStyle(Palette.ink2)
            if let count {
                Text(count).font(.footnote).foregroundStyle(Palette.ink3)
            }
        }
    }
}

/// Vellum card: radius 20, padding 16, no stroke, no shadow.
struct Card<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        content
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Palette.vellum, in: .rect(cornerRadius: 20, style: .continuous))
    }
}
