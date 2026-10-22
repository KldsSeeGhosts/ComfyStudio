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

    static let ground = color(light: "#F7F7F7", dark: "#141414")
    static let raised = color(light: "#FFFFFF", dark: "#1F1F1F")
    static let overlay = color(light: "#FFFFFF", dark: "#222222")
    static let fill1 = color(light: "#00000008", dark: "#FFFFFF09")
    static let fill2 = color(light: "#0000000E", dark: "#FFFFFF0F")
    static let fill3 = color(light: "#00000016", dark: "#FFFFFF18")
    static let separator = color(light: "#00000013", dark: "#FFFFFF13", lightHC: "#0000001F", darkHC: "#FFFFFF1F")
    static let separatorStrong = color(light: "#0000001F", dark: "#FFFFFF1F", lightHC: "#00000033", darkHC: "#FFFFFF33")
    static let text1 = color(light: "#171717", dark: "#EDEDED")
    static let text2 = color(light: "#4D4D4D", dark: "#B8B8B8")
    static let text3 = color(light: "#6E6E6E", dark: "#8C8C8C", lightHC: "#4D4D4D", darkHC: "#B8B8B8")
    static let text4 = color(light: "#A8A8A8", dark: "#5C5C5C")
    static let strong = color(light: "#171717", dark: "#EDEDED")
    static let strongPressed = color(light: "#333333", dark: "#FFFFFF")
    static let onStrong = color(light: "#FFFFFF", dark: "#141414")
    static let controlOn = color(light: "#171717", dark: "#9E9E9E", darkHC: "#BDBDBD")
    static let accent = color(light: "#C15F3C", dark: "#C15F3C")
    static let accentSoft = color(light: "#D97757", dark: "#D97757")
    static let accentText = color(light: "#A94F30", dark: "#E8957A", lightHC: "#8A3F25", darkHC: "#F2A58B")
    static let accentWash = color(light: "#D977571F", dark: "#D9775724")
    static let ok = color(light: "#2F8A4C", dark: "#6FC488")
    static let warn = color(light: "#9A6A0D", dark: "#E0B25A")
    static let fault = color(light: "#C0352B", dark: "#F07C6F")
    static let warnWash = color(light: "#FBF3E0", dark: "#2B2416")
    static let warnInk = color(light: "#4A3608", dark: "#F0DBA8")
    static let warnLine = color(light: "#ECD9A6", dark: "#4F4020")
    static let faultWash = color(light: "#C0352B14", dark: "#F07C6F1A")
    static let well = color(light: "#262626", dark: "#0B0B0B")
    static let onWell = color(light: "#F2F2F2", dark: "#F2F2F2")
    static let onWellDim = color(light: "#BDBDBD", dark: "#BDBDBD")
    static let tagGeneral = color(light: "#3F6EA3", dark: "#8FB4E3")
    static let tagCopyright = color(light: "#86509A", dark: "#C79AD6")
}

extension UIColor {
    /// Parses #RRGGBB or #RRGGBBAA (alpha last) into a UIColor.
    convenience init?(hex: String) {
        var text = hex.trimmingCharacters(in: .whitespaces)
        if text.hasPrefix("#") { text.removeFirst() }
        guard text.count == 6 || text.count == 8,
              let value = UInt32(text, radix: 16) else { return nil }
        let hasAlpha = text.count == 8
        let rgb = hasAlpha ? value >> 8 : value
        self.init(red: CGFloat((rgb >> 16) & 0xFF) / 255,
                  green: CGFloat((rgb >> 8) & 0xFF) / 255,
                  blue: CGFloat(rgb & 0xFF) / 255,
                  alpha: hasAlpha ? CGFloat(value & 0xFF) / 255 : 1)
    }
}

// MARK: - Typography (design spec section 3)

extension Font {
    /// New York serif only for calm moments: empty states, the Connect hero, offline, and the idle well.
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
            .tint(Palette.text1)
            .foregroundStyle(Palette.text1)
            .background(Palette.ground)
            .scrollContentBackground(.hidden)
    }
}

extension View {
    func studioRoot() -> some View { modifier(RootModifier()) }
}

/// Section label above cards: .subheadline.semibold, text2, with a text3 count, sentence case.
struct SectionLabel: View {
    let text: String
    var count: String?

    var body: some View {
        HStack(spacing: 6) {
            Text(text).font(.subheadline.weight(.semibold)).foregroundStyle(Palette.text2)
            if let count {
                Text(count).font(.footnote).foregroundStyle(Palette.text3)
            }
        }
    }
}

/// Raised card: radius 16, padding 16, a 0.5pt inside separator stroke, no shadow.
/// Increased contrast uses a 1pt separatorStrong inside stroke.
struct Card<Content: View>: View {
    @Environment(\.colorSchemeContrast) private var contrast
    @ViewBuilder var content: Content

    var body: some View {
        content
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Palette.raised, in: .rect(cornerRadius: 16, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .strokeBorder(contrast == .increased ? Palette.separatorStrong : Palette.separator,
                                  lineWidth: contrast == .increased ? 1 : 0.5)
            }
    }
}
