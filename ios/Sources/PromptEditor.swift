import SwiftUI
import UIKit

// MARK: - Prompt editor (design spec 6.4)

struct PromptEditor: View {
    @Binding var text: String
    var negative: Bool
    @FocusState private var focused: Bool

    var body: some View {
        TextField(
            negative ? "Negative prompt" : "Describe the image",
            text: $text,
            prompt: Text(negative ? "What to avoid" : "Describe the image").foregroundStyle(Palette.ink3),
            axis: .vertical
        )
        .font(negative ? .subheadline : .body)
        .foregroundStyle(negative ? Palette.ink2 : Palette.ink)
        .lineLimit(negative ? 2...5 : 3...8)
        .focused($focused)
        .autocorrectionDisabled()
        .textInputAutocapitalization(.never)
    }
}
