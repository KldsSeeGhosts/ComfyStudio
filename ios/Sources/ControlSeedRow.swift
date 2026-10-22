import SwiftUI
import UIKit

// MARK: - Seed row (design spec 6.5)

struct SeedRow: View {
    @Bindable var model: StudioModel
    let control: Control

    /// Largest seed Swift can hold exactly in a Double.
    private static let maxSeed: Double = 9_007_199_254_740_991
    private static let maxRoll: UInt64 = 1 << 50

    @State private var editing = false
    @State private var draft = ""
    @State private var rolls = 0
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Text(control.label).font(.body).foregroundStyle(Palette.text1)
                Spacer(minLength: 8)
                if locked {
                    Image(systemName: "lock.fill")
                        .font(.caption)
                        .foregroundStyle(Palette.text3)
                }
                if editing {
                    TextField("", text: $draft)
                        .font(.body.monospaced())
                        .foregroundStyle(Palette.text1)
                        .keyboardType(.numberPad)
                        .multilineTextAlignment(.trailing)
                        .frame(width: 160)
                        .focused($focused)
                        .task { focused = true }
                        .onSubmit { finish() }
                        .onChange(of: focused) { _, isFocused in
                            if !isFocused && editing { finish() }
                        }
                        .toolbar {
                            ToolbarItemGroup(placement: .keyboard) {
                                Spacer()
                                Button("Done") { finish() }
                            }
                        }
                } else {
                    Text(seedText)
                        .font(.body.monospaced())
                        .foregroundStyle(Palette.text1)
                        .lineLimit(1)
                        .minimumScaleFactor(0.7)
                        .textSelection(.enabled)
                        .onTapGesture {
                            draft = seedText
                            editing = true
                        }
                }
                diceButton
            }
            Picker("Seed mode", selection: $model.seedMode) {
                Text("Random").tag(PromptTransform.SeedMode.random)
                Text("Fixed").tag(PromptTransform.SeedMode.fixed)
                Text("+1 each run").tag(PromptTransform.SeedMode.increment)
            }
            .pickerStyle(.segmented)
            Text(footer).font(.footnote).foregroundStyle(Palette.text3)
        }
    }

    private var seed: Double {
        Swift.min(Swift.max(control.value.numberValue ?? 0, 0), Self.maxSeed)
    }

    private var seedText: String {
        String(format: "%.0f", seed)
    }

    /// The lock marks the modes that reuse this seed.
    private var locked: Bool {
        model.seedMode == .fixed || model.seedMode == .increment
    }

    private var footer: String {
        switch model.seedMode {
        case .random: return "A new seed every run."
        case .fixed: return "Uses this seed every run."
        case .increment: return "Adds one to the seed after each run."
        }
    }

    private var diceButton: some View {
        Button {
            model.setValue(control: control, value: .number(Double(UInt64.random(in: 0...Self.maxRoll))))
            rolls += 1
        } label: {
            Image(systemName: "dice")
                .font(.system(size: 22))
                .foregroundStyle(Palette.text2)
                .frame(width: 44, height: 44)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Roll a new seed")
        .sensoryFeedback(.impact(weight: .light, intensity: 0.6), trigger: rolls)
    }

    private func finish() {
        if let parsed = Double(draft.trimmingCharacters(in: .whitespaces)) {
            // Typing a seed by hand means it should be kept.
            if model.seedMode == .random { model.seedMode = .fixed }
            let value = Swift.min(Swift.max(parsed.rounded(), 0), Self.maxSeed)
            model.setValue(control: control, value: .number(value))
        }
        editing = false
    }
}
