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

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if model.workflowList.count >= 2 {
                WorkflowSwitcher(model: model)
            }
            prompt
            strip
        }
        .padding(.horizontal, 14)
        .padding(.top, 14)
        .padding(.bottom, 10)
        .background(Palette.overlay, in: .rect(cornerRadius: 20, style: .continuous))
        // No hairline at rest: an accent ring while typing, a visible edge for Increase Contrast.
        .overlay {
            if editing || contrast == .increased {
                RoundedRectangle(cornerRadius: 20, style: .continuous)
                    .strokeBorder(border, lineWidth: 1)
            }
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
                onEditingChanged: { editing = $0 },
                fieldKey: "prompt"
            )
            .id("composer-prompt")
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
                            Text("Edit")
                        }
                        chipLabel {
                            Image(systemName: "slider.horizontal.3")
                        }
                    }
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Edit")
                .accessibilityHint("Prompt, avoid, workflow, model and sampling")
            }
            countMenu
            Spacer(minLength: 4)
            if model.isRunning {
                StopButtonView(model: model)
                    .transition(.scale(scale: 0.9).combined(with: .opacity))
            }
            AutoButtonView(model: model)
            GenerateButtonView(model: model, dismissesKeyboard: onTune != nil)
        }
        .animation(Motion.snappy, value: model.isRunning)
    }

    private func chipLabel<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        HStack(spacing: 5) { content() }
            .font(.subheadline.weight(.medium))
            .foregroundStyle(Palette.text2)
            .lineLimit(1)
            .padding(.horizontal, 10)
            .frame(minHeight: 44)
            .background(Palette.fill2, in: .rect(cornerRadius: 10, style: .continuous))
            .contentShape(.rect)
    }

    /// How many runs one Generate queues.
    private var countMenu: some View {
        RunCountMenu(model: model)
    }

}

// MARK: - Workflow switcher (desktop `composer::quick_switcher`)

/// The server's workflows as one row of quiet tabs above the prompt. A tap switches and keeps
/// the prompt's subject with the new workflow's own trigger and quality tags; a run already
/// queued keeps its own prompt.
struct WorkflowSwitcher: View {
    @Bindable var model: StudioModel

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 4) {
                    ForEach(model.workflowList, id: \.self) { name in
                        let active = model.workflowName == name
                        Button {
                            guard !active else { return }
                            Task { await model.loadWorkflow(name: name) }
                        } label: {
                            Text(name)
                                .font(.subheadline.weight(.medium))
                                .foregroundStyle(active ? Palette.accentText : Palette.text2)
                                .lineLimit(1)
                                .padding(.horizontal, 12)
                                .frame(minHeight: 32)
                                .background(active ? Palette.accentWash : Color.clear, in: .capsule)
                                .contentShape(.capsule)
                        }
                        .buttonStyle(.plain)
                        .id(name)
                        .accessibilityAddTraits(active ? [.isSelected] : [])
                        .accessibilityHint(active ? "" : "Keeps your prompt")
                    }
                }
            }
            // Tabs fade out at the card's edges rather than stop on a line.
            .mask {
                HStack(spacing: 0) {
                    LinearGradient(colors: [.clear, .black], startPoint: .leading, endPoint: .trailing).frame(width: 14)
                    Rectangle()
                    LinearGradient(colors: [.black, .clear], startPoint: .leading, endPoint: .trailing).frame(width: 14)
                }
            }
            .onAppear { proxy.scrollTo(model.workflowName, anchor: .center) }
            .onChange(of: model.workflowName) { _, name in
                withAnimation(Motion.snappy) { proxy.scrollTo(name, anchor: .center) }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Workflows")
    }
}

// MARK: - Shared run controls (composer, Edit sheet, wide pane; all 44 pt)

/// Runs per Generate selector, 44 pt, shared by the composer and every Edit action bar.
struct RunCountMenu: View {
    @Bindable var model: StudioModel

    private static let runCounts = [1, 2, 3, 4, 6, 8, 12, 16]

    var body: some View {
        Menu {
            Picker("Runs per Generate", selection: $model.runCount) {
                ForEach(Self.runCounts, id: \.self) { count in
                    Text("×\(count)").tag(count)
                }
            }
        } label: {
            Text("×\(model.runCount)")
                .monospacedDigit()
                .font(.subheadline.weight(.medium))
                .foregroundStyle(Palette.text1)
                .lineLimit(1)
                .padding(.horizontal, 10)
                .frame(minWidth: 44, minHeight: 44)
                .background(Palette.fill2, in: .rect(cornerRadius: 10, style: .continuous))
                .contentShape(.rect)
        }
        .sensoryFeedback(.selection, trigger: model.runCount)
        .accessibilityLabel("Runs per Generate")
        .accessibilityValue("\(model.runCount)")
    }
}

/// Stop capsule with a touch-and-hold menu to clear the queue.
struct StopButtonView: View {
    @Bindable var model: StudioModel

    var body: some View {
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
            .frame(minHeight: 44)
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
}

/// Auto queues another run whenever the queue empties, like Generate forever on the desktop.
struct AutoButtonView: View {
    @Bindable var model: StudioModel

    var body: some View {
        Button {
            model.auto.toggle()
            // The queue is already empty, so Auto starts the first run itself.
            if model.auto, !model.isRunning, model.canGenerate {
                Task { await model.generate() }
            }
        } label: {
            Image(systemName: "infinity")
                .font(.system(size: 16, weight: .semibold))
                .foregroundStyle(model.auto ? Palette.accentText : Palette.text2)
                .frame(width: 44, height: 44)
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
}

/// Generate capsule. In the Edit bars it grows to fill the row.
struct GenerateButtonView: View {
    @Bindable var model: StudioModel
    var grows = false
    var dismissesKeyboard = false
    @State private var generated = 0

    var body: some View {
        let disabled = !model.canGenerate
        Button {
            generated += 1
            if dismissesKeyboard { dismissKeyboard() }
            Task { await model.generate() }
        } label: {
            ViewThatFits(in: .horizontal) {
                label(showsText: true)
                label(showsText: false)
            }
        }
        .buttonStyle(GenerateStyle(disabled: disabled))
        .disabled(disabled)
        .sensoryFeedback(.impact(flexibility: .soft), trigger: generated)
        .accessibilityLabel("Generate")
        .accessibilityHint(model.generateDisabledReason ?? "Queues \(model.runCount) run\(model.runCount == 1 ? "" : "s").")
    }

    private func label(showsText: Bool) -> some View {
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
        .frame(minWidth: 44, minHeight: 44)
        .modifier(FlexibleWidth(enabled: grows))
    }

    private struct FlexibleWidth: ViewModifier {
        var enabled: Bool
        func body(content: Content) -> some View {
            if enabled { content.frame(maxWidth: .infinity) } else { content }
        }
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

/// Auto, Stop and Generate pinned at the bottom of the Edit sheet and the wide pane,
/// in a safe-area inset so the keyboard never covers them (brief 9.2).
struct EditActionBar: View {
    @Bindable var model: StudioModel
    var dismissesKeyboardOnGenerate = false

    var body: some View {
        HStack(spacing: 8) {
            AutoButtonView(model: model)
            RunCountMenu(model: model)
            if model.isRunning {
                StopButtonView(model: model)
                    .transition(.opacity)
            }
            GenerateButtonView(model: model, grows: true, dismissesKeyboard: dismissesKeyboardOnGenerate)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(Palette.ground)
        .animation(Motion.snappy, value: model.isRunning)
    }
}

/// Ends editing wherever it is, so the keyboard and its shortcut bar leave the screen.
@MainActor
func dismissKeyboard() {
    UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
}

/// True when a keyboard notification's end frame is actually on screen. Rotation can
/// post a will-show whose frame ends offscreen; trusting it would pin the strip forever.
func keyboardIsOnScreen(_ note: Notification) -> Bool {
    guard let raw = note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? NSValue else { return true }
    let frame = raw.cgRectValue
    let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
    let screenHeight = scenes.first?.screen.bounds.height ?? (frame.origin.y + 1)
    return frame.height > 0 && frame.origin.y < screenHeight - 1
}
