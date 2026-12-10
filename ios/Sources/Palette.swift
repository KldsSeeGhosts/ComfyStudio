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

    // Neutral studio palette, the same tokens as the desktop app (`theme.rs`): zero-chroma
    // greys, one cobalt accent, and media overlay tokens that stay the same in both themes.
    static let ground = color(light: "#F3F3F3", dark: "#101010")          // canvas
    static let raised = color(light: "#FFFFFF", dark: "#181818")          // cards
    static let overlay = color(light: "#FFFFFF", dark: "#1F1F1F")         // floating: composer, popovers
    static let fill1 = color(light: "#00000008", dark: "#FFFFFF09")
    static let fill2 = color(light: "#0000000D", dark: "#FFFFFF0F")       // hover
    static let fill3 = color(light: "#00000017", dark: "#FFFFFF1A")       // press
    static let separator = color(light: "#00000014", dark: "#FFFFFF14", lightHC: "#00000026", darkHC: "#FFFFFF26")
    static let separatorStrong = color(light: "#00000026", dark: "#FFFFFF26", lightHC: "#00000040", darkHC: "#FFFFFF40")
    static let text1 = color(light: "#141414", dark: "#F2F2F2")           // ink
    static let text2 = color(light: "#595959", dark: "#A8A8A8")           // muted
    static let text3 = color(light: "#616161", dark: "#8A8A8A", lightHC: "#4D4D4D", darkHC: "#B8B8B8") // faint
    static let text4 = color(light: "#A8A8A8", dark: "#5C5C5C")           // disabled
    static let controlOn = color(light: "#141414", dark: "#F2F2F2")       // slider fill
    static let accent = color(light: "#3A57E8", dark: "#4762F0")
    static let accentPressed = color(light: "#2840B8", dark: "#344BC2")
    static let onAccent = color(light: "#FFFFFF", dark: "#FFFFFF")
    static let accentSoft = color(light: "#2F49CF", dark: "#93A5FF")      // live: run in progress
    static let accentText = color(light: "#2F49CF", dark: "#93A5FF", lightHC: "#2840B8", darkHC: "#B3C0FF")
    static let accentWash = color(light: "#3A57E81A", dark: "#4762F029")  // selected, open, on
    static let ok = color(light: "#176B42", dark: "#4CC38A")
    static let warn = color(light: "#7A4F00", dark: "#E5A13A")
    static let fault = color(light: "#B42A23", dark: "#FF7B72")
    static let warnWash = color(light: "#FBF3E0", dark: "#2B2416")
    static let warnInk = color(light: "#4A3608", dark: "#F0DBA8")
    static let warnLine = color(light: "#ECD9A6", dark: "#4F4020")
    static let faultWash = color(light: "#FBE6E3", dark: "#3A1B19")
    static let well = color(light: "#E8E8E8", dark: "#080808")            // behind media
    static let shadow = color(light: "#00000029", dark: "#0000008C")
    // On media, identical in both themes.
    static let glass = Color(uiColor: UIColor(hex: "#0000009E")!)
    static let glassInk = Color.white
    /// Label ink on a white media pill: dark in both themes, so the label keeps 4.5:1 on white.
    static let mediaButtonInk = Color(uiColor: UIColor(hex: "#141414")!)
    static let glassMuted = Color(uiColor: UIColor(hex: "#E0E0E0")!)
    static let tagGeneral = color(light: "#175F9E", dark: "#7FB6F5")
    static let tagCopyright = color(light: "#5E3BB5", dark: "#B79CF2")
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
    /// Titles for calm moments: empty states and the Connect hero. San Francisco, like the
    /// desktop app's title style; no serif.
    static func display(_ size: CGFloat, relativeTo style: TextStyle) -> Font {
        .system(style, design: .default).weight(.semibold)
    }

    static var displayL: Font { .display(28, relativeTo: .title) }
    static var displayM: Font { .display(20, relativeTo: .title3) }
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

/// Section label above cards: footnote medium in faint, with the count beside it, sentence case.
struct SectionLabel: View {
    let text: String
    var count: String?

    var body: some View {
        HStack(spacing: 6) {
            Text(text).font(.footnote.weight(.medium)).foregroundStyle(Palette.text3)
            if let count {
                Text(count).font(.footnote.monospacedDigit()).foregroundStyle(Palette.text3.opacity(0.8))
            }
        }
        // Section labels are VoiceOver headings, so the rotor jumps Prompt, Avoid, Workflow...
        .accessibilityAddTraits(.isHeader)
    }
}

/// Raised card: radius 12, padding 14, a hairline inside separator stroke, no shadow.
/// Increased contrast uses a 1pt separatorStrong inside stroke.
struct Card<Content: View>: View {
    @Environment(\.colorSchemeContrast) private var contrast
    @ViewBuilder var content: Content

    var body: some View {
        content
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Palette.raised, in: .rect(cornerRadius: 12, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .strokeBorder(contrast == .increased ? Palette.separatorStrong : Palette.separator,
                                  lineWidth: contrast == .increased ? 1 : 0.5)
            }
    }
}

// MARK: - Brand mark (desktop `brand.rs`: an open ring releasing a rounded square)

/// The ring and take mark on a 128 unit grid: ring centre (60, 64), radii 27 to 45 with an
/// 84 degree opening on the right, and the take, a 30 unit rounded square, in the accent.
struct StudioMark: View {
    var body: some View {
        GeometryReader { proxy in
            let unit = min(proxy.size.width, proxy.size.height) / 128
            ZStack(alignment: .topLeading) {
                Circle()
                    .trim(from: 42.0 / 360, to: 318.0 / 360)
                    .stroke(Palette.text1, style: StrokeStyle(lineWidth: 18 * unit, lineCap: .butt))
                    .frame(width: 72 * unit, height: 72 * unit)
                    .offset(x: 24 * unit, y: 28 * unit)
                RoundedRectangle(cornerRadius: 8.5 * unit, style: .continuous)
                    .fill(Palette.accent)
                    .frame(width: 30 * unit, height: 30 * unit)
                    .offset(x: 85 * unit, y: 49 * unit)
            }
        }
        .aspectRatio(1, contentMode: .fit)
        .accessibilityHidden(true)
    }
}
