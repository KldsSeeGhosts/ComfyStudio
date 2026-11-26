import SwiftUI

// MARK: - Composer (desktop `composer.rs`)

/// The prompt and the run controls in one floating card, the same shape as the desktop prompt
/// bar: the prompt on top, then a strip with Tune and the run count on the leading side and
/// Stop, Auto and Generate on the trailing side, where the thumb is.
struct Composer: View {
    @Bindable var model: StudioModel
    /// Narrow screens open Tune as a sheet from here; wide ones show it beside the stage.
    var onTune: (() -> Void)?
    var promptMinHeight: CGFloat = 24
    var promptMaxHeight: CGFloat = 132

    @Environment(\.colorSchemeContrast) private var contrast
    @State private var editing = false
    @State private var generated = 0

    private static let runCounts = [1, 2, 3, 4, 6, 8, 12, 16]

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            prompt
            strip
        }
        .padding(.horizontal, 14)
        .padding(.top, 14)
        .padding(.bottom, 10)
        .background(Palette.overlay, in: .rect(cornerRadius: 20, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 20, style: .continuous)
                .strokeBorder(border, lineWidth: editing || contrast == .increased ? 1 : 0.5)
        }
        .shadow(color: Palette.shadow, radius: 20, y: 10)
        .animation(.easeOut(duration: Motion.fast), value: editing)
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
    }

    private var border: Color {
        if editing { return Palette.accentText.opacity(0.6) }
        return contrast == .increased ? Palette.separatorStrong : Palette.separator
    }

    // MARK: Prompt

    @ViewBuilder
    private var prompt: some View {
        if let control = ComposerPrompt.main(model.controls) {
            PromptEditor(
                text: Binding(
                    get: { model.control(id: control.id)?.value.stringValue ?? "" },
                    set: { model.setValue(control: model.control(id: control.id) ?? control, value: .string($0)) }
                ),
                negative: false,
                minHeight: promptMinHeight,
                maxHeight: promptMaxHeight,
                placeholder: "Describe an image",
                onEditingChanged: { editing = $0 }
            )
            .padding(.horizontal, 2)
        } else {
            Text(model.workflow == nil ? "Choose a workflow to start" : "This workflow has no prompt")
                .font(.body)
                .foregroundStyle(Palette.text3)
                .frame(maxWidth: .infinity, minHeight: promptMinHeight, alignment: .topLeading)
        }
    }

    // MARK: Strip

    private var strip: some View {
        HStack(spacing: 6) {
            if let onTune {
                Button(action: onTune) {
                    // Drops to the icon when Stop needs the room.
                    ViewThatFits(in: .horizontal) {
                        chipLabel {
                            Image(systemName: "slider.horizontal.3")
                            Text("Tune")
                        }
                        chipLabel {
                            Image(systemName: "slider.horizontal.3")
                        }
                    }
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Tune")
                .accessibilityHint("Avoid, model and sampling")
            }
            countMenu
            Spacer(minLength: 4)
            if model.isRunning {
                stopButton
                    .transition(.scale(scale: 0.9).combined(with: .opacity))
            }
            autoButton
            generateButton
        }
        .frame(height: 40)
        .animation(Motion.snappy, value: model.isRunning)
    }

    private func chipLabel<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        HStack(spacing: 5) { content() }
            .font(.subheadline.weight(.medium))
            .foregroundStyle(Palette.text2)
            .lineLimit(1)
            .padding(.horizontal, 10)
            .frame(height: 34)
            .background(Palette.fill2, in: .rect(cornerRadius: 10, style: .continuous))
            .contentShape(.rect)
    }

    /// How many runs one Generate queues.
    private var countMenu: some View {
        Menu {
            Picker("Runs per Generate", selection: $model.runCount) {
                ForEach(Self.runCounts, id: \.self) { count in
                    Text("×\(count)").tag(count)
                }
            }
        } label: {
            chipLabel {
                Text("×\(model.runCount)").monospacedDigit()
            }
        }
        .sensoryFeedback(.selection, trigger: model.runCount)
        .accessibilityLabel("Runs per Generate")
        .accessibilityValue("\(model.runCount)")
    }

    private var stopButton: some View {
        Button {
            Task { await model.stop() }
        } label: {
            HStack(spacing: 6) {
                RoundedRectangle(cornerRadius: 2, style: .continuous)
                    .fill(Palette.fault)
                    .frame(width: 8, height: 8)
                Text("Stop")
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(Palette.fault)
            }
            .padding(.horizontal, 12)
            .frame(height: 34)
            .background(Palette.fault.opacity(0.12), in: .capsule)
            .contentShape(.capsule)
        }
        .buttonStyle(.plain)
        .contextMenu {
            Button {
                Task { await model.stop() }
            } label: {
                Label("Stop this run", systemImage: "stop.circle")
            }
            Button(role: .destructive) {
                Task { await model.stopAll() }
            } label: {
                Label("Stop and clear queue", systemImage: "xmark.circle")
            }
        }
        .accessibilityHint("Stops the current run. Touch and hold to clear the queue.")
    }

    /// Auto queues another run whenever the queue empties, like Generate forever on the desktop.
    private var autoButton: some View {
        Button {
            model.auto.toggle()
            // The queue is already empty, so Auto starts the first run itself.
            if model.auto, !model.isRunning, !isDisabled {
                Task { await model.generate() }
            }
        } label: {
            Image(systemName: "infinity")
                .font(.system(size: 16, weight: .semibold))
                .foregroundStyle(model.auto ? Palette.accentText : (isDisabled ? Palette.text4 : Palette.text2))
                .frame(width: 40, height: 40)
                .background(model.auto ? Palette.accentWash : .clear, in: .circle)
                .overlay {
                    Circle().strokeBorder(model.auto ? Palette.accent.opacity(0.55) : Palette.separatorStrong, lineWidth: 1)
                }
                .contentShape(.circle)
        }
        .buttonStyle(.plain)
        .sensoryFeedback(.selection, trigger: model.auto)
        .accessibilityLabel("Auto")
        .accessibilityValue(model.auto ? "On" : "Off")
        .accessibilityHint("Keeps generating: queues a run whenever the queue is empty.")
    }

    private var isDisabled: Bool { model.connection != .connected || model.workflow == nil }

    private var generateButton: some View {
        Button {
            generated += 1
            // Out of the way, so the run is in view as it develops.
            if onTune != nil { dismissKeyboard() }
            Task { await model.generate() }
        } label: {
            ViewThatFits(in: .horizontal) {
                generateLabel(showsText: true)
                generateLabel(showsText: false)
            }
        }
        .buttonStyle(GenerateStyle(disabled: isDisabled))
        .disabled(isDisabled)
        .sensoryFeedback(.impact(flexibility: .soft), trigger: generated)
        .accessibilityLabel("Generate")
        .accessibilityHint(isDisabled ? "Connect to a server first." : "Queues \(model.runCount) run\(model.runCount == 1 ? "" : "s").")
    }

    private func generateLabel(showsText: Bool) -> some View {
        HStack(spacing: 6) {
            if showsText {
                Text("Generate")
                    .font(.subheadline.weight(.semibold))
                    .lineLimit(1)
                    .fixedSize()
            }
            Image(systemName: "arrow.up")
                .font(.system(size: 15, weight: .semibold))
        }
        .padding(.horizontal, showsText ? 16 : 0)
        .frame(minWidth: 40, minHeight: 40)
    }

    private struct GenerateStyle: ButtonStyle {
        var disabled: Bool

        func makeBody(configuration: Configuration) -> some View {
            configuration.label
                .foregroundStyle(disabled ? Palette.text3 : Palette.onAccent)
                .background(
                    disabled ? Palette.text1.opacity(0.12) : (configuration.isPressed ? Palette.accentPressed : Palette.accent),
                    in: .capsule
                )
                .shadow(color: disabled ? .clear : Palette.accent.opacity(0.35), radius: 9, y: 3)
                .scaleEffect(configuration.isPressed && !disabled ? 0.95 : 1)
                .animation(.easeOut(duration: Motion.fast), value: configuration.isPressed)
                .contentShape(.capsule)
        }
    }
}

/// Ends editing wherever it is, so the keyboard and its shortcut bar leave the screen.
@MainActor
func dismissKeyboard() {
    UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
}
