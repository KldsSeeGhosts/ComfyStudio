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
    @State private var loraSheet = false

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
        .sheet(isPresented: $loraSheet) {
            LoraSheet(model: model)
                .presentationDetents([.medium, .large])
                .presentationDragIndicator(.visible)
        }
    }

    /// The editor stops growing on a whole line, so a long prompt never shows half a line
    /// at rest; while it scrolls, the last few points fade instead of cutting a line.
    private var promptLimit: CGFloat {
        let pitch = UIFont.preferredFont(forTextStyle: .body).lineHeight + 2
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
            if !ControlGrouping.loras(model.controls).isEmpty {
                loraButton
            }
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
            .font(.subheadline.weight(.medium))
            .foregroundStyle(Palette.text2)
            .lineLimit(1)
            .padding(.horizontal, 10)
            .frame(minHeight: 44)
            .background(Palette.fill2, in: .rect(cornerRadius: 10, style: .continuous))
            .contentShape(.rect)
    }

    /// The workflow's LoRAs at a glance, one tap from their switches: one LoRA by name and
    /// strength (or Off), several by how many are on.
    private var loraButton: some View {
        let loras = ControlGrouping.loras(model.controls)
        let on = loras.filter { model.loraIsOn($0.id) }
        let single = loras.count == 1 ? loras.first : nil
        let name = single.map { LoraCard.displayName($0.name.value.stringValue ?? "LoRA").replacingOccurrences(of: "_", with: " ") } ?? "LoRAs"
        let value: String = {
            if let single {
                guard model.loraIsOn(single.id) else { return "Off" }
                return ControlNumber.format(single.strengths.first?.value.numberValue ?? 1, step: 0.05)
            }
            return "\(on.count)/\(loras.count)"
        }()
        let dot = Circle()
            .fill(on.isEmpty ? Palette.text3 : Palette.accentText)
            .frame(width: 7, height: 7)
        return Button { loraSheet = true } label: {
            ViewThatFits(in: .horizontal) {
                chipLabel {
                    dot
                    Text(name).lineLimit(1).frame(maxWidth: 110, alignment: .leading)
                    Text(value).monospacedDigit().foregroundStyle(on.isEmpty ? Palette.text3 : Palette.text1)
                }
                chipLabel {
                    dot
                    Text("LoRA")
                    Text(value).monospacedDigit()
                }
                chipLabel { dot; Text("LoRA") }
                chipLabel { dot; Image(systemName: "square.stack.3d.up") }
            }
        }
        .buttonStyle(.plain)
        // Shrinks before Generate gives up its label.
        .layoutPriority(-1)
        .animation(Motion.snappy, value: on.count)
        .accessibilityLabel("LoRAs, \(on.count) of \(loras.count) on")
        .accessibilityHint("Switch LoRAs for the next run")
    }

    /// How many runs one Generate queues.
    private var countMenu: some View {
        RunCountMenu(model: model)
    }

}

// MARK: - Workflow switcher (desktop `composer::quick_switcher`)

/// The server's workflows as one row of quiet tabs above the prompt, pinned ones first. A tap
/// switches and keeps the prompt's subject with the new workflow's own trigger and quality
/// tags; a run already queued keeps its own prompt. Long names shorten to their variant or
/// base (`PromptHead.quickLabel`). While a switch loads, its tab shows a spinner and the
/// active tab cancels it. The row stays inside the card, scrolls by whole tabs and fades at
/// its edges; the trailing menu pins and orders workflows.
struct WorkflowSwitcher: View {
    @Bindable var model: StudioModel

    var body: some View {
        let order = model.quickOrder
        let activeName = model.pendingWorkflowName ?? model.workflowName
        HStack(spacing: 2) {
            TabFitLayout(activeIndex: order.firstIndex(of: activeName)) {
                ForEach(order, id: \.self) { name in
                    tab(name)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .clipped()
            moreMenu
        }
        .padding(.horizontal, -6)
        .animation(Motion.snappy, value: model.pendingWorkflowName)
        .animation(Motion.snappy, value: model.workflowName)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Workflows")
    }

    private func tab(_ name: String) -> some View {
        let active = model.workflowName == name
        let loading = model.pendingWorkflowName == name
        let label = PromptHead.quickLabel(name, among: model.workflowList)
        return Button {
            model.switchWorkflow(to: name)
        } label: {
            HStack(spacing: 6) {
                if loading {
                    ProgressView().controlSize(.mini).tint(Palette.accentText)
                        .transition(.scale.combined(with: .opacity))
                }
                Text(label)
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .frame(maxWidth: 170)
            }
            .font(.subheadline.weight(.medium))
            .foregroundStyle(active || loading ? Palette.accentText : Palette.text2)
            .padding(.horizontal, 12)
            .frame(minHeight: 44)
            .background {
                Capsule()
                    .fill(active ? Palette.accentWash : Color.clear)
                    .frame(height: 34)
            }
            .overlay {
                if loading {
                    Capsule().strokeBorder(Palette.accentText.opacity(0.5), lineWidth: 1).frame(height: 34)
                }
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .id(name)
        .accessibilityLabel(name)
        .accessibilityValue(loading ? "Loading" : "")
        .accessibilityAddTraits(active ? [.isSelected] : [])
        .accessibilityHint(active && model.pendingWorkflowName != nil ? "Cancels the switch" : (active ? "" : "Keeps your prompt"))
    }

    /// Every workflow, with pins and their order; a tap on a name switches.
    private var moreMenu: some View {
        Menu {
            if let pending = model.pendingWorkflowName {
                Button(role: .cancel) { model.cancelWorkflowSwitch() } label: {
                    Label("Stop loading \(PromptHead.quickLabel(pending, among: model.workflowList))", systemImage: "xmark")
                }
            }
            Section {
                ForEach(model.quickOrder, id: \.self) { name in
                    Button { model.switchWorkflow(to: name) } label: {
                        Label(name, systemImage: model.workflowName == name ? "checkmark" : (model.quickPins.contains(name) ? "pin.fill" : "circle"))
                    }
                }
            }
            Menu {
                ForEach(model.quickOrder, id: \.self) { name in
                    let pinned = model.quickPins.contains(name)
                    Menu {
                        Button { model.toggleQuickPin(name) } label: {
                            Label(pinned ? "Unpin" : "Pin to the front", systemImage: pinned ? "pin.slash" : "pin")
                        }
                        if pinned {
                            Button { model.moveQuickPin(name, by: -1) } label: { Label("Move left", systemImage: "arrow.left") }
                                .disabled(model.quickPins.first == name)
                            Button { model.moveQuickPin(name, by: 1) } label: { Label("Move right", systemImage: "arrow.right") }
                                .disabled(model.quickPins.last == name)
                        }
                    } label: {
                        Label(name, systemImage: pinned ? "pin.fill" : "pin")
                    }
                }
            } label: {
                Label("Pin and order", systemImage: "pin")
            }
        } label: {
            Image(systemName: "chevron.down")
                .font(.footnote.weight(.semibold))
                .foregroundStyle(Palette.text2)
                .frame(width: 44, height: 44)
                .contentShape(.rect)
        }
        .accessibilityLabel("All workflows")
        .accessibilityHint("Switch, pin and order workflows")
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
                        .font(.footnote)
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
                    .font(.subheadline.weight(.medium))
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
