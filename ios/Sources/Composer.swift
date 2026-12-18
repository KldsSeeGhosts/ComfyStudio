import SwiftUI

// MARK: - Composer (desktop `composer.rs`)

/// The prompt and the run controls in one card under the picture: the subject prompt on top,
/// then what the next run looks like at a glance (ratio, the selected model, the LoRAs that
/// are on with their strength), then Edit and the run count on the leading side and Stop,
/// Auto and Generate on the trailing side, where the thumb is. The workflow is chosen in the
/// header only.
struct Composer: View {
    @Bindable var model: StudioModel
    /// Narrow screens open Tune as a sheet from here; wide ones show it beside the stage.
    var onTune: (() -> Void)?
    var promptMinHeight: CGFloat = 24
    var promptMaxHeight: CGFloat = 132

    @Environment(\.colorSchemeContrast) private var contrast
    @State private var editing = false
    @State private var loraSheet = false

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            prompt
            CreateSummaryRow(model: model, onLoras: { loraSheet = true })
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
        .sheet(isPresented: $loraSheet) {
            LoraSheet(model: model)
                .presentationDetents([.medium, .large])
                .presentationDragIndicator(.visible)
        }
    }

    /// The editor stops growing on a whole line, so a long prompt never shows half a line
    /// at rest; while it scrolls, the last few points fade instead of cutting a line.
    private var promptLimit: CGFloat {
        let pitch = UIFont.studioPrompt(negative: false).lineHeight + 2
        let lines = max(1, ((promptMaxHeight + 2) / pitch).rounded(.down))
        return lines * pitch - 2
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
                maxHeight: promptLimit,
                placeholder: "Describe an image",
                onEditingChanged: { editing = $0 },
                fieldKey: "prompt"
            )
            .id("composer-prompt")
            .padding(.horizontal, 2)
            .padding(.bottom, 4)
            .mask {
                VStack(spacing: 0) {
                    Rectangle()
                    LinearGradient(colors: [.black, .black.opacity(0)], startPoint: .top, endPoint: .bottom)
                        .frame(height: 8)
                }
            }
        } else {
            NoPromptNotice(hasWorkflow: model.workflow != nil)
                .frame(minHeight: promptMinHeight, alignment: .topLeading)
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
                .layoutPriority(1)
        }
        .animation(Motion.snappy, value: model.isRunning)
    }

    private func chipLabel<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        HStack(spacing: 5) { content() }
            .font(.studio(.subheadline, strong: true))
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

// MARK: - Summary row

/// The honest empty prompt: a workflow with no editable prompt still runs, with its saved text.
struct NoPromptNotice: View {
    var hasWorkflow: Bool

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: hasWorkflow ? "text.badge.xmark" : "square.stack.3d.up")
                .foregroundStyle(Palette.text3)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(hasWorkflow ? "No editable prompt" : "Choose a workflow to start")
                    .font(.studio(.body))
                    .foregroundStyle(Palette.text2)
                if hasWorkflow {
                    Text("This workflow has no prompt field Studio can edit. Generate runs it with its own text.")
                        .font(.studio(.footnote))
                        .foregroundStyle(Palette.text3)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
    }
}

/// Ratio, the selected model and the LoRAs that are on, each one tap from its control. Model
/// lists the files this workflow's loader accepts, never other workflows. Scrolls sideways when
/// it does not fit, so no chip wraps or squeezes Generate.
struct CreateSummaryRow: View {
    @Bindable var model: StudioModel
    var onLoras: () -> Void
    @State private var overflow: Edge.Set = []

    var body: some View {
        let controls = model.controls
        let size = ControlGrouping.sampling(controls).size
        let modelControl = ControlGrouping.primaryModelControls(controls).first
        let loras = ControlGrouping.loras(controls)
        if size != nil || modelControl != nil || !loras.isEmpty {
            ScrollView(.horizontal) {
                HStack(spacing: 6) {
                    if let size {
                        RatioMenu(model: model, width: size.width, height: size.height) { current in
                            chip(icon: "aspectratio", text: current)
                        }
                        .accessibilityLabel("Aspect ratio")
                    }
                    if let modelControl {
                        ChoiceTrigger(model: model, control: modelControl) {
                            chip(icon: "cube", text: LoraCard.displayName(modelControl.value.stringValue ?? "Model"), maxWidth: 180)
                        }
                        .accessibilityLabel("Model")
                        .accessibilityValue(LoraCard.displayName(modelControl.value.stringValue ?? "Not set"))
                        .accessibilityHint("Choose another file this workflow's loader accepts")
                    }
                    ForEach(loras.filter { model.loraIsOn($0.id) }) { lora in
                        let name = LoraCard.displayName(lora.name.value.stringValue ?? "LoRA")
                        let strength = lora.strengths.first?.value.numberValue
                        Button(action: onLoras) {
                            chip(icon: "square.stack.3d.up", text: name, value: strength.map { ControlNumber.format($0, step: 0.05) }, maxWidth: 150, accent: true)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("LoRA \(name)")
                        .accessibilityValue(strength.map { "On, strength \(ControlNumber.format($0, step: 0.05))" } ?? "On")
                        .accessibilityHint("Edit LoRAs")
                    }
                    let off = loras.filter { !model.loraIsOn($0.id) }.count
                    if off > 0 {
                        Button(action: onLoras) {
                            chip(icon: "square.stack.3d.up", text: off == loras.count ? "LoRAs off" : "\(off) off")
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("\(off) LoRA\(off == 1 ? "" : "s") off")
                        .accessibilityHint("Edit LoRAs")
                    }
                }
                .padding(.horizontal, 1)
            }
            .scrollIndicators(.hidden)
            .onScrollGeometryChange(for: Edge.Set.self) { geometry in
                var edges: Edge.Set = []
                if geometry.visibleRect.minX > 1 { edges.insert(.leading) }
                if geometry.visibleRect.maxX < geometry.contentSize.width - 1 { edges.insert(.trailing) }
                return edges
            } action: { _, edges in
                overflow = edges
            }
            .mask {
                HStack(spacing: 0) {
                    if overflow.contains(.leading) {
                        LinearGradient(colors: [.clear, .black], startPoint: .leading, endPoint: .trailing)
                            .frame(width: 18)
                    }
                    Color.black
                    if overflow.contains(.trailing) {
                        LinearGradient(colors: [.black, .clear], startPoint: .leading, endPoint: .trailing)
                            .frame(width: 18)
                    }
                }
            }
            .dynamicTypeSize(...DynamicTypeSize.accessibility1)
        }
    }

    private func chip(icon: String, text: String, value: String? = nil, maxWidth: CGFloat = 140, accent: Bool = false) -> some View {
        HStack(spacing: 5) {
            Image(systemName: icon)
                .font(.studio(.caption, strong: true))
                .foregroundStyle(accent ? Palette.accentText : Palette.text3)
            Text(text)
                .lineLimit(1)
                .truncationMode(.middle)
                .frame(maxWidth: maxWidth, alignment: .leading)
            if let value {
                Text(value).monospacedDigit().foregroundStyle(Palette.text2)
            }
        }
        .font(.studio(.footnote, strong: true))
        .foregroundStyle(Palette.text1)
        .padding(.horizontal, 10)
        .frame(minHeight: 32)
        .background(Palette.fill2, in: .capsule)
        .frame(minHeight: 44)
        .contentShape(.rect)
    }
}

/// Lays tabs in a row and shows only the ones that fit whole; the rest wait in the menu.
/// When the active tab would not fit, it takes the last place that does, so it always shows.
struct TabFitLayout: Layout {
    var activeIndex: Int?
    var spacing: CGFloat = 2

    /// Which tabs show, in the order they draw, for these widths in `limit` points.
    static func visible(widths: [CGFloat], limit: CGFloat, spacing: CGFloat, active: Int?) -> [Int] {
        func fit(_ indices: [Int], _ budget: CGFloat) -> [Int] {
            var used: CGFloat = 0
            var out: [Int] = []
            for i in indices {
                let next = used + (out.isEmpty ? 0 : spacing) + widths[i]
                if next > budget { break }
                used = next
                out.append(i)
            }
            return out
        }
        let all = Array(widths.indices)
        let shown = fit(all, limit)
        guard let active, widths.indices.contains(active), !shown.contains(active) else { return shown }
        let rest = fit(all.filter { $0 != active }, limit - widths[active] - spacing)
        return rest + [active]
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let sizes = subviews.map { $0.sizeThatFits(.unspecified) }
        let natural = sizes.reduce(0) { $0 + $1.width } + spacing * CGFloat(max(sizes.count - 1, 0))
        return CGSize(width: proposal.width ?? natural, height: sizes.map(\.height).max() ?? 0)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let sizes = subviews.map { $0.sizeThatFits(.unspecified) }
        let shown = Self.visible(widths: sizes.map(\.width), limit: bounds.width, spacing: spacing, active: activeIndex)
        var x = bounds.minX
        for i in shown {
            subviews[i].place(at: CGPoint(x: x, y: bounds.midY), anchor: .leading, proposal: ProposedViewSize(sizes[i]))
            x += sizes[i].width + spacing
        }
        // The rest sit outside the clipped row.
        for i in subviews.indices where !shown.contains(i) {
            subviews[i].place(at: CGPoint(x: bounds.maxX + 10_000, y: bounds.midY), anchor: .leading, proposal: ProposedViewSize(sizes[i]))
        }
    }
}

/// The loaded workflow's LoRAs in one sheet: each with its switch and strength.
struct LoraSheet: View {
    @Bindable var model: StudioModel
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    Text("Switches apply to the next run. Runs already queued keep theirs.")
                        .font(.studio(.footnote))
                        .foregroundStyle(Palette.text3)
                    ForEach(ControlGrouping.loras(model.controls)) { lora in
                        LoraCard(model: model, nameControl: lora.name)
                    }
                }
                .padding(16)
            }
            .navigationTitle("LoRAs")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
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
                .font(.studio(.subheadline, strong: true))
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
            // Drops to the square alone when the strip is short, never a wrapped label.
            ViewThatFits(in: .horizontal) {
                label(showsText: true)
                label(showsText: false)
            }
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Stop")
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

    private func label(showsText: Bool) -> some View {
        HStack(spacing: 6) {
            RoundedRectangle(cornerRadius: 2, style: .continuous)
                .fill(Palette.fault)
                .frame(width: 8, height: 8)
            if showsText {
                Text("Stop")
                    .font(.studio(.subheadline, strong: true))
                    .foregroundStyle(Palette.fault)
                    .lineLimit(1)
                    .fixedSize()
            }
        }
        .padding(.horizontal, showsText ? 12 : 0)
        .frame(minWidth: 44, minHeight: 44)
        .background(Palette.fault.opacity(0.12), in: .capsule)
        .contentShape(.capsule)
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
    /// Owns the hardware keyboard shortcut; only one visible Generate should.
    var takesShortcut = true
    @State private var generated = 0
    @State private var confirmSaved = false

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
        .modifier(GenerateShortcut(enabled: takesShortcut))
        // No touch-and-hold menu here: a long press must never be one gesture away from
        // an ordinary run. Run once as saved has its own button in Edit and in the draft.
        .runAsSavedConfirmation(model: model, isPresented: $confirmSaved)
        .sensoryFeedback(.impact(flexibility: .soft), trigger: generated)
        .accessibilityLabel("Generate")
        .accessibilityHint(model.generateDisabledReason ?? "Queues \(model.runCount) run\(model.runCount == 1 ? "" : "s").")
        .accessibilityActions {
            if RunAsSavedButton.blockedReason(model) == nil {
                Button("Run once as saved") { confirmSaved = true }
            }
        }
    }

    /// Command Return generates from a hardware keyboard, even while typing the prompt.
    private struct GenerateShortcut: ViewModifier {
        var enabled: Bool
        func body(content: Content) -> some View {
            if enabled { content.keyboardShortcut(.return, modifiers: .command) } else { content }
        }
    }

    private func label(showsText: Bool) -> some View {
        HStack(spacing: 6) {
            if showsText {
                Text("Generate")
                    .font(.studio(.subheadline, strong: true))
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
            RunAsSavedButton(model: model)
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
