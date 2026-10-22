import SwiftUI
import UIKit

// MARK: - Suggestion strip (design spec section 6.4)

/// What the keyboard strip shows. The prompt editor's coordinator fills it; the strip only reads.
@MainActor
@Observable
final class PromptSuggestionState {
    var suggestions: [TagSuggestion] = []
    var used: Set<String> = []
    var style: TagStyle = .spaces
    var token: TagIndex.TagToken?
}

/// The strip pinned above the keyboard: chips that insert a tag, and a dismiss button. It always
/// keeps the bar, so the keyboard height does not jump when the suggestions run out.
struct PromptSuggestionStrip: View {
    let state: PromptSuggestionState
    var onPick: (TagSuggestion) -> Void
    var onDismiss: () -> Void

    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var scrolledID: String?

    /// 44pt, 52pt at accessibility sizes (design spec section 8.1).
    static func barHeight(for typeSize: DynamicTypeSize) -> CGFloat {
        typeSize.isAccessibilitySize ? 52 : 44
    }

    var body: some View {
        HStack(spacing: 0) {
            if state.suggestions.isEmpty {
                Spacer(minLength: 0)
            } else {
                ScrollView(.horizontal) {
                    HStack(spacing: 8) {
                        ForEach(state.suggestions) { suggestion in
                            chip(suggestion)
                        }
                    }
                    .padding(.leading, 12)
                    .padding(.trailing, 8)
                    .scrollTargetLayout()
                }
                .scrollIndicators(.hidden)
                .scrollPosition(id: $scrolledID, anchor: .leading)
                .onChange(of: state.suggestions) {
                    var transaction = Transaction()
                    transaction.disablesAnimations = true
                    withTransaction(transaction) { scrolledID = nil }
                }
            }
            dismissButton
        }
        .frame(height: Self.barHeight(for: typeSize))
        .frame(maxWidth: .infinity)
        .background(Palette.ground)
    }

    private var chipHeight: CGFloat { typeSize.isAccessibilitySize ? 44 : 36 }

    private func chip(_ suggestion: TagSuggestion) -> some View {
        let used = state.used.contains(TagIndex.searchKey(suggestion.tag.name))
        return Button {
            onPick(suggestion)
        } label: {
            PromptSuggestionChip(
                suggestion: suggestion,
                used: used,
                style: state.style,
                query: state.token?.query ?? "",
                height: chipHeight
            )
        }
        .buttonStyle(.plain)
        .id(suggestion.id)
        .accessibilityLabel(suggestion.tag.name)
        .accessibilityValue("\(TagIndex.formatCount(suggestion.tag.count)) posts")
        .accessibilityHint("Inserts this tag.")
    }

    private var dismissButton: some View {
        Button(action: onDismiss) {
            Image(systemName: "keyboard.chevron.compact.down")
                .font(.system(size: 17))
                .foregroundStyle(Palette.text2)
                .frame(width: 44, height: 44)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Hide keyboard")
    }
}

// MARK: - Chip

struct PromptSuggestionChip: View {
    let suggestion: TagSuggestion
    let used: Bool
    let style: TagStyle
    let query: String
    let height: CGFloat

    var body: some View {
        HStack(spacing: 6) {
            Circle()
                .fill(dotColor)
                .frame(width: 7, height: 7)
                .accessibilityHidden(true)
            labelText
                .foregroundStyle(used ? Palette.text3 : Palette.text1)
            if used {
                Image(systemName: "checkmark")
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(Palette.text3)
            }
            Text(TagIndex.formatCount(suggestion.tag.count))
                .font(.caption2.monospacedDigit())
                .foregroundStyle(Palette.text3)
        }
        .padding(.horizontal, 12)
        .frame(height: height)
        .background(Palette.fill2, in: .capsule)
        .contentShape(.capsule)
    }

    /// General and copyright tags keep their category color; everything else is neutral.
    private var dotColor: Color {
        switch suggestion.tag.category {
        case 0: return Palette.tagGeneral
        case 3: return Palette.tagCopyright
        default: return Palette.text3
        }
    }

    private var labelText: Text {
        let name = TagIndex.label(suggestion.tag.name, style: style)
        let key = TagIndex.searchKey(query)
        let nameKey = TagIndex.searchKey(suggestion.tag.name)
        let text: Text
        if !key.isEmpty, nameKey.hasPrefix(key), key.count < name.count {
            let split = name.index(name.startIndex, offsetBy: key.count)
            text = Text(String(name[name.startIndex..<split])).font(.subheadline.weight(.semibold))
                + Text(String(name[split...])).font(.subheadline)
        } else {
            text = Text(name).font(.subheadline)
        }
        return text
    }
}
