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

    // Shared with desktop theme.rs. Media overlays stay dark in both appearances.
    static let chrome = color(light: "#FFFAFF", dark: "#15121C")
    static let ground = color(light: "#FCF6FB", dark: "#100E17")          // canvas
    static let raised = color(light: "#FFFFFF", dark: "#1D1927")          // cards
    static let overlay = color(light: "#FFFFFF", dark: "#292436")         // floating: composer, popovers
    static let fill1 = color(light: "#6E235008", dark: "#FFE0F509")
    static let fill2 = color(light: "#6E23500D", dark: "#FFE0F512")       // hover
    static let fill3 = color(light: "#6E23501C", dark: "#FFB3CF24")       // press
    static let separator = color(light: "#E9DBE7", dark: "#353041", lightHC: "#00000026", darkHC: "#FFFFFF26")
    static let separatorStrong = color(light: "#CCB9CD", dark: "#51465E", lightHC: "#00000040", darkHC: "#FFFFFF40")
    static let text1 = color(light: "#27172C", dark: "#FAF7FF")           // ink
    static let text2 = color(light: "#5C4B66", dark: "#C9C2D6")           // muted
    static let text3 = color(light: "#73617B", dark: "#AAA3BB", lightHC: "#4D4D4D", darkHC: "#B8B8B8") // faint
    static let text4 = color(light: "#A692A7", dark: "#72677D")           // disabled
    static let controlOn = accent
    static let accent = color(light: "#C3125C", dark: "#FF488E")
    static let accentPressed = color(light: "#920B43", dark: "#F13D80")
    static let onAccent = color(light: "#FFFFFF", dark: "#210C1B")
    static let accentSoft = color(light: "#12688B", dark: "#69D4FF")      // live: run in progress
    static let accentText = color(light: "#B20F54", dark: "#FF78B0", lightHC: "#90073D", darkHC: "#FFB3CF")
    static let accentWash = color(light: "#ED277914", dark: "#FF488E24")  // selected, open, on
    static let ok = color(light: "#176B42", dark: "#4DE4AC")
    static let warn = color(light: "#7A4F00", dark: "#FFBC46")
    static let fault = color(light: "#B42437", dark: "#FF718B")
    static let warnWash = color(light: "#FBF3E0", dark: "#2B2416")
    static let warnInk = color(light: "#4A3608", dark: "#F0DBA8")
    static let warnLine = color(light: "#ECD9A6", dark: "#4F4020")
    static let faultWash = color(light: "#FFEBEE", dark: "#411E2B")
    static let well = color(light: "#F2E9F2", dark: "#0C0A11")            // behind media
    static let shadow = color(light: "#00000029", dark: "#0000008C")
    // On media, identical in both themes.
    static let glass = Color(uiColor: UIColor(hex: "#100B19BF")!)
    static let glassInk = Color.white
    static let mediaLive = Color(uiColor: UIColor(hex: "#69D4FF")!)
    static let mediaFavorite = Color(uiColor: UIColor(hex: "#FF78B0")!)
    /// Label ink on a white media pill: dark in both themes, so the label keeps 4.5:1 on white.
    static let mediaButtonInk = Color(uiColor: UIColor(hex: "#211525")!)
    static let glassMuted = Color(uiColor: UIColor(hex: "#EEE6F8")!)
    static let tagGeneral = color(light: "#175F9E", dark: "#69D4FF")
    static let tagCopyright = color(light: "#5E3BB5", dark: "#C5A4FF")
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
    static func display(_ size: CGFloat, relativeTo style: TextStyle) -> Font {
        .custom("FugazOne-Regular", size: size, relativeTo: style)
    }

    static func studio(_ style: TextStyle, strong: Bool = false) -> Font {
        let size: CGFloat = switch style {
        case .caption2: 11
        case .caption: 12
        case .footnote: 13
        case .subheadline: 15
        case .callout: 16
        default: 17
        }
        return .custom(strong || style == .headline ? "Outfit-SemiBold" : "Outfit-Regular",
                       size: size, relativeTo: style)
    }

    static var displayL: Font { .display(28, relativeTo: .title) }
    static var displayM: Font { .display(20, relativeTo: .title3) }
    static var numeric: Font { .studio(.body).monospacedDigit() }
    static var technical: Font { .body.monospaced() }
}

// The composer's line-height measurement and UITextView must use the same face.
extension UIFont {
    static func studioPrompt(negative: Bool) -> UIFont {
        let style: UIFont.TextStyle = negative ? .subheadline : .body
        let system = UIFont.preferredFont(forTextStyle: style)
        return UIFont(name: "Outfit-Regular", size: system.pointSize) ?? system
    }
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
            .font(.studio(.body))
            .tint(Palette.accentText)
            .foregroundStyle(Palette.text1)
            .background(Palette.ground)
            .scrollContentBackground(.hidden)
    }
}

extension View {
    func studioRoot() -> some View { modifier(RootModifier()) }
}

/// Section heading above cards, with an optional count in the accent color.
struct SectionLabel: View {
    let text: String
    var count: String?

    var body: some View {
        HStack(spacing: 6) {
            Text(text).font(.studio(.subheadline, strong: true)).foregroundStyle(Palette.text1)
            if let count {
                Text(count).font(.studio(.footnote).monospacedDigit()).foregroundStyle(Palette.accentText)
            }
        }
        // Section labels are VoiceOver headings, so the rotor jumps Prompt, Avoid, Workflow...
        .accessibilityAddTraits(.isHeader)
    }
}

/// Raised card: radius 16, padding 14, a hairline inside separator stroke, no shadow.
/// Increased contrast uses a 1pt separatorStrong inside stroke.
struct Card<Content: View>: View {
    @Environment(\.colorSchemeContrast) private var contrast
    @ViewBuilder var content: Content

    var body: some View {
        content
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Palette.raised, in: .rect(cornerRadius: 16, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .strokeBorder(contrast == .increased ? Palette.separatorStrong : Palette.separator,
                                  lineWidth: contrast == .increased ? 1 : 0.5)
            }
    }
}

// MARK: - Brand mark

/// The same template as the desktop toolbar, with a transparent glint.
struct StudioMark: View {
    var body: some View {
        Image("StudioMark")
            .resizable()
            .scaledToFit()
            .foregroundStyle(Palette.accent)
            .accessibilityHidden(true)
    }
}
