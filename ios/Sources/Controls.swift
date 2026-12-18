import SwiftUI
import UIKit

// MARK: - Tune (Avoid, Model, Sampling)

/// The prompt field the composer shows: the workflow's "Prompt", else its first positive text.
enum ComposerPrompt {
    static func main(_ controls: [Control]) -> Control? {
        controls.first { $0.group == .prompt && $0.label == "Prompt" }
            ?? controls.first { $0.group == .prompt && $0.label != "Negative prompt" }
    }

    /// Every other prompt field, Avoid included, for the Tune sections.
    static func others(_ controls: [Control]) -> [Control] {
        let mainId = main(controls)?.id
        return controls.filter { $0.group == .prompt && $0.id != mainId }
    }
}

/// Everything under the prompt in Edit, shared by the compact panel and the unfolded pane.
/// The look of the next run comes first (model, ratio and size, LoRAs, seed); encoders,
/// VAEs, Avoid, per-pass sampling and raw controls wait under Advanced. The workflow itself
/// is chosen in the header, never here, so a model swap never reads as a workflow switch.
struct TuneSections: View {
    @Bindable var model: StudioModel
    @SceneStorage("create.advancedOpen") private var advancedOpen = false
    /// Preset choices read after the draft settles, never while rendering or typing.
    @State private var presets = PresetChoicesState()

    var body: some View {
        let controls = model.controls
        let models = ControlGrouping.primaryModelControls(controls)
        let loras = ControlGrouping.loras(controls)
        let sampling = ControlGrouping.sampling(controls)
        VStack(alignment: .leading, spacing: 20) {
            if !models.isEmpty || sampling.size != nil {
                section("Look") {
                    Card {
                        VStack(spacing: 10) {
                            ForEach(models) { control in
                                ModelChoiceRow(model: model, control: control)
                            }
                            if let size = sampling.size {
                                AspectRatioRow(model: model, width: size.width, height: size.height)
                                StepperRow(model: model, control: size.width, range: ControlRange.size(size.width), step: 64)
                                StepperRow(model: model, control: size.height, range: ControlRange.size(size.height), step: 64)
                                if let batch = size.batch {
                                    StepperRow(model: model, control: batch, range: ControlRange.batch(batch), step: 1)
                                }
                            }
                        }
                    }
                }
            }
            if !loras.isEmpty {
                section("LoRAs", count: "\(loras.filter { model.loraIsOn($0.id) }.count) of \(loras.count) on") {
                    VStack(spacing: 8) {
                        ForEach(loras) { lora in
                            LoraCard(model: model, nameControl: lora.name)
                        }
                    }
                }
            }
            if let seed = sampling.seed {
                section("Seed") {
                    Card { SeedRow(model: model, control: seed) }
                }
            }
            if AdvancedSections.hasContent(controls) {
                DisclosureGroup(isExpanded: $advancedOpen) {
                    AdvancedSections(model: model, presets: presets.choices(for: model)) {
                        presets.refresh(model)
                    }
                    .padding(.top, 12)
                } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Advanced")
                            .font(.studio(.subheadline, strong: true))
                            .foregroundStyle(Palette.text1)
                        Text(AdvancedSections.summary(controls, hasPresets: !presets.choices(for: model).isEmpty))
                            .font(.studio(.footnote))
                            .foregroundStyle(Palette.text3)
                            .lineLimit(2)
                    }
                    .frame(minHeight: 44, alignment: .leading)
                    .contentShape(.rect)
                }
                .tint(Palette.text2)
                .accessibilityHint("Avoid, encoders, VAE, sampling passes and every other control")
            }
        }
        .padding(.horizontal, 16)
        // Matching walks the graph, so it waits for the draft to settle and reruns only
        // when the draft or workflow changes. Applying a choice refreshes at once.
        .task(id: "\(model.workflowName)-\(model.draftRevision)") {
            if presets.workflowName != model.workflowName {
                presets.refresh(model)
                return
            }
            try? await Task.sleep(for: .milliseconds(300))
            guard !Task.isCancelled else { return }
            presets.refresh(model)
        }
    }

    private func section<Content: View>(_ title: String, count: String? = nil, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionLabel(text: title, count: count)
                .padding(.leading, 4)
            content()
        }
    }
}

/// The selected model file, and the files the workflow's own loader accepts. It changes
/// only that loader input; switching the whole workflow is the header's chooser.
struct ModelChoiceRow: View {
    @Bindable var model: StudioModel
    let control: Control

    var body: some View {
        ChoiceTrigger(model: model, control: control) {
            HStack(spacing: 10) {
                Image(systemName: "cube")
                    .font(.studio(.subheadline))
                    .foregroundStyle(Palette.text3)
                    .frame(width: 22)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                        .font(.studio(.footnote))
                        .foregroundStyle(Palette.text3)
                    Text(fileName)
                        .font(.studio(.body))
                        .foregroundStyle(Palette.text1)
                        .lineLimit(2)
                        .truncationMode(.middle)
                        .multilineTextAlignment(.leading)
                }
                Spacer(minLength: 8)
                if !control.choiceNames.isEmpty {
                    Text("\(control.choiceNames.count)")
                        .font(.studio(.footnote).monospacedDigit())
                        .foregroundStyle(Palette.text3)
                        .accessibilityHidden(true)
                    Image(systemName: control.needsChoiceList ? "chevron.right" : "chevron.up.chevron.down")
                        .font(.studio(.caption2))
                        .foregroundStyle(Palette.text3)
                }
            }
            .frame(minHeight: 52)
            .contentShape(.rect)
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel(title)
        .accessibilityValue(fileName)
        .accessibilityHint(control.choiceNames.isEmpty
            ? "The server lists no other files for this loader"
            : "Choose another file this workflow's loader accepts. The workflow stays the same.")
    }

    private var fileName: String {
        control.value.stringValue.map(LoraCard.displayName) ?? "Not set"
    }

    private var title: String {
        let shared = model.controls.filter { ControlGrouping.primaryModelKeys.contains($0.key) }.count > 1
        return shared ? "Model, \(control.nodeTitle)" : "Model"
    }
}

/// Avoid and other prompt fields, text encoders and VAE, each sampling pass by name, and
/// the remaining raw controls. Labels name the node when two passes share a field.
struct AdvancedSections: View {
    @Bindable var model: StudioModel
    var presets: [PromptTransform.PresetChoice] = []
    var onApplyPreset: () -> Void = {}
    @Environment(\.colorSchemeContrast) private var contrast

    static func hasContent(_ controls: [Control]) -> Bool {
        let sampling = ControlGrouping.sampling(controls)
        return !ComposerPrompt.others(controls).isEmpty
            || !ControlGrouping.encoderControls(controls).isEmpty
            || !sampling.numbers.isEmpty || !sampling.choices.isEmpty
            || !sampling.booleans.isEmpty || !sampling.more.isEmpty
    }

    /// One line under the Advanced title naming what it holds.
    static func summary(_ controls: [Control], hasPresets: Bool = false) -> String {
        var parts: [String] = []
        if hasPresets { parts.append("presets") }
        if ComposerPrompt.others(controls).contains(where: { $0.label == "Negative prompt" }) { parts.append("Avoid") }
        if !ControlGrouping.encoderControls(controls).isEmpty { parts.append("encoders and VAE") }
        let sampling = ControlGrouping.sampling(controls)
        if !sampling.numbers.isEmpty || !sampling.choices.isEmpty {
            let passes = Set((sampling.numbers + sampling.choices).map(\.nodeId)).count
            parts.append(passes > 1 ? "\(passes) sampling passes" : "sampling")
        }
        if !sampling.booleans.isEmpty || !sampling.more.isEmpty { parts.append("other controls") }
        guard let first = parts.first else { return "" }
        let capitalized = first.prefix(1).uppercased() + first.dropFirst()
        return ([capitalized] + parts.dropFirst()).joined(separator: ", ")
    }

    var body: some View {
        let controls = model.controls
        let sampling = ControlGrouping.sampling(controls)
        let encoders = ControlGrouping.encoderControls(controls)
        let passes = Self.passes(sampling.numbers + sampling.choices)
        VStack(alignment: .leading, spacing: 18) {
            if !presets.isEmpty {
                group("Presets for this workflow") {
                    PresetChoicesCard(model: model, choices: presets, onApply: onApplyPreset)
                }
            }
            ForEach(ComposerPrompt.others(controls)) { control in
                group(control.label == "Negative prompt" ? "Avoid" : control.label) {
                    PromptEditor(
                        text: binding(for: control),
                        negative: control.label == "Negative prompt",
                        minHeight: 44,
                        maxHeight: 160,
                        fieldKey: control.label == "Negative prompt" ? "avoid" : "prompt-\(control.label)"
                    )
                    .id("edit-field-\(control.label)")
                    .padding(14)
                    .background(Palette.raised, in: .rect(cornerRadius: 12, style: .continuous))
                    .overlay {
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .strokeBorder(contrast == .increased ? Palette.separatorStrong : Palette.separator,
                                          lineWidth: contrast == .increased ? 1 : 0.5)
                    }
                }
            }
            if !encoders.isEmpty {
                group("Encoders and VAE") {
                    Card {
                        VStack(spacing: 10) {
                            ForEach(encoders) { control in
                                ChoiceRow(model: model, control: control, label: Self.title(control, among: encoders))
                            }
                        }
                    }
                }
            }
            ForEach(passes, id: \.nodeId) { pass in
                group(passes.count > 1 ? "Sampling, \(pass.title)" : "Sampling") {
                    Card {
                        VStack(spacing: 14) {
                            ForEach(pass.controls) { control in
                                if control.kind == .select {
                                    ChoiceRow(model: model, control: control)
                                } else {
                                    NumericControlRow(model: model, control: control)
                                }
                            }
                        }
                    }
                }
            }
            if !sampling.booleans.isEmpty || !sampling.more.isEmpty {
                group("Other controls") {
                    Card {
                        VStack(spacing: 14) {
                            ForEach(sampling.booleans) { control in
                                BooleanRow(model: model, control: control, label: Self.title(control, among: sampling.booleans))
                            }
                            if !sampling.more.isEmpty {
                                MoreSection(model: model, controls: sampling.more)
                            }
                        }
                    }
                }
            }
        }
    }

    struct Pass: Equatable {
        var nodeId: String
        var title: String
        var controlIds: [String]
        var controls: [Control]

        static func == (a: Pass, b: Pass) -> Bool {
            a.nodeId == b.nodeId && a.title == b.title && a.controlIds == b.controlIds
        }
    }

    /// Sampling controls grouped by their node, in node id order, so each
    /// named pass (base, refiner, upscale) keeps its own sampler, Steps and Denoise.
    static func passes(_ controls: [Control]) -> [Pass] {
        var order: [String] = []
        var grouped: [String: [Control]] = [:]
        for control in controls {
            if grouped[control.nodeId] == nil { order.append(control.nodeId) }
            grouped[control.nodeId, default: []].append(control)
        }
        order.sort { $0.localizedStandardCompare($1) == .orderedAscending }
        let titles = order.map { id in grouped[id]?.first?.nodeTitle ?? id }
        return order.enumerated().map { index, id in
            let title = titles[index]
            let duplicate = titles.filter { $0 == title }.count > 1
            let sorted = (grouped[id] ?? []).sorted {
                (rank($0), $0.label) < (rank($1), $1.label)
            }
            return Pass(nodeId: id, title: duplicate ? "\(title) #\(id)" : title,
                        controlIds: sorted.map(\.id), controls: sorted)
        }
    }

    private static func rank(_ control: Control) -> Int {
        switch control.key {
        case let key where key.hasPrefix("sampler"): return 0
        case let key where key.hasPrefix("scheduler"): return 1
        case "steps": return 2
        case "cfg": return 3
        case "denoise": return 4
        default: return 5
        }
    }

    static func title(_ control: Control, among controls: [Control]) -> String {
        let shared = controls.contains { $0.id != control.id && $0.label == control.label }
        return shared ? "\(control.label), \(control.nodeTitle)" : control.label
    }

    private func group<Content: View>(_ title: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionLabel(text: title)
                .padding(.leading, 4)
            content()
        }
    }

    private func binding(for control: Control) -> Binding<String> {
        Binding(
            get: { model.control(id: control.id)?.value.stringValue ?? "" },
            set: { model.setValue(control: model.control(id: control.id) ?? control, value: .string($0)) }
        )
    }
}

// MARK: - Preset choices

/// The preset choices last read from the draft, and the workflow they were read for.
/// Choices from another workflow are never shown, so a switch cannot leave stale rows.
struct PresetChoicesState: Equatable {
    var workflowName = ""
    var revision = -1
    var list: [PromptTransform.PresetChoice] = []

    @MainActor func choices(for model: StudioModel) -> [PromptTransform.PresetChoice] {
        workflowName == model.workflowName && model.pendingWorkflowName == nil ? list : []
    }

    @MainActor mutating func refresh(_ model: StudioModel) {
        guard revision != model.draftRevision || workflowName != model.workflowName else { return }
        workflowName = model.workflowName
        revision = model.draftRevision
        list = model.presetChoices
    }
}

/// Opt-in values known to suit this workflow's model, shown only when the draft's graph
/// matches one. Each row names the value it sets and the value now; the one the draft
/// already uses is marked Current. Nothing applies until a row is tapped, and a tap
/// changes only that value in the draft.
struct PresetChoicesCard: View {
    @Bindable var model: StudioModel
    let choices: [PromptTransform.PresetChoice]
    var onApply: () -> Void
    @State private var applied = 0

    /// Why a choice cannot apply right now: Auto would pick it up mid-run, and a
    /// workflow still loading would get a choice meant for the one before it.
    static func blockedReason(_ model: StudioModel) -> String? {
        if let pending = model.pendingWorkflowName { return "Waiting for \(pending) to load." }
        if model.auto { return "Turn off Auto first, so a preset does not change Auto's runs." }
        return nil
    }

    var body: some View {
        let reason = Self.blockedReason(model)
        Card {
            VStack(alignment: .leading, spacing: 4) {
                ForEach(choices, id: \.id) { choice in
                    Button {
                        guard Self.blockedReason(model) == nil, !choice.selected else { return }
                        if model.applyPresetChoice(id: choice.id) { applied += 1 }
                        onApply()
                    } label: {
                        row(choice)
                    }
                    .buttonStyle(.plain)
                    .disabled(reason != nil)
                    .accessibilityLabel(Self.spoken(choice.label))
                    .accessibilityValue(choice.selected ? "Current" : "")
                    .accessibilityAddTraits(choice.selected ? .isSelected : [])
                    .accessibilityHint(choice.selected ? "" : (reason ?? "Changes only this value in the draft"))
                    .accessibilityIdentifier("preset-\(choice.id)")
                }
                Text(reason ?? "Changes only that value in this draft. Reset to saved puts it back.")
                    .font(.studio(.footnote))
                    .foregroundStyle(reason == nil ? Palette.text3 : Palette.text2)
                    .padding(.top, 4)
            }
        }
        .sensoryFeedback(.selection, trigger: applied)
    }

    private func row(_ choice: PromptTransform.PresetChoice) -> some View {
        let parts = Self.split(choice.label)
        return HStack(spacing: 10) {
            Image(systemName: choice.selected ? "checkmark.circle.fill" : "circle")
                .font(.studio(.body))
                .foregroundStyle(choice.selected ? Palette.accentText : Palette.text3)
                .frame(width: 22)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(parts.action)
                    .font(.studio(.body))
                    .foregroundStyle(Palette.text1)
                    .multilineTextAlignment(.leading)
                if let now = parts.now {
                    Text(now)
                        .font(.studio(.footnote))
                        .foregroundStyle(Palette.text3)
                }
            }
            Spacer(minLength: 8)
            if choice.selected {
                Text("Current")
                    .font(.studio(.footnote, strong: true))
                    .foregroundStyle(Palette.accentText)
                    .padding(.horizontal, 8)
                    .frame(minHeight: 24)
                    .background(Palette.accentWash, in: .capsule)
            }
        }
        .frame(minHeight: 48)
        .contentShape(.rect)
    }

    /// "Set steps to 24 (now 28)" reads as the change, then "Now 28" below it.
    static func split(_ label: String) -> (action: String, now: String?) {
        guard label.hasSuffix(")"), let open = label.range(of: " (now ", options: .backwards) else {
            return (label, nil)
        }
        let action = String(label[..<open.lowerBound])
        let now = String(label[open.upperBound..<label.index(before: label.endIndex)])
        return (action, "Now \(now)")
    }

    static func spoken(_ label: String) -> String {
        let parts = split(label)
        return parts.now.map { "\(parts.action), \($0.lowercased())" } ?? parts.action
    }
}

// MARK: - More (design spec 4.3.1)

/// Controls the sampling card does not show elsewhere, collapsed by default.
struct MoreSection: View {
    @Bindable var model: StudioModel
    let controls: [Control]
    @State private var expanded = false

    var body: some View {
        DisclosureGroup(isExpanded: $expanded) {
            VStack(spacing: 14) {
                ForEach(controls) { control in
                    switch control.kind {
                    case .number:
                        NumericControlRow(model: model, control: control, label: title(for: control))
                    case .select:
                        ChoiceRow(model: model, control: control, label: title(for: control))
                    default:
                        BooleanRow(model: model, control: control, label: title(for: control))
                    }
                }
            }
            .padding(.top, 14)
        } label: {
            Text("More")
                .font(.studio(.subheadline, strong: true))
                .foregroundStyle(Palette.text2)
        }
        .tint(Palette.text2)
    }

    private func title(for control: Control) -> String {
        let shared = controls.contains { $0.id != control.id && $0.label == control.label }
        return shared ? "\(control.label), \(control.nodeTitle)" : control.label
    }
}

// MARK: - Numeric rows (design spec 6.5)

/// A numeric control as a slider, or as a type-to-enter field when it has no sane range.
struct NumericControlRow: View {
    @Bindable var model: StudioModel
    let control: Control
    var label: String? = nil

    var body: some View {
        if let config = ControlRange.slider(for: control) {
            SliderRow(model: model, control: control, range: config.range, step: config.step, label: label)
        } else {
            NumberFieldRow(model: model, control: control, label: label)
        }
    }
}

struct SliderRow: View {
    @Bindable var model: StudioModel
    let control: Control
    let range: ClosedRange<Double>
    let step: Double
    var label: String? = nil
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        // At accessibility sizes the label sits above the value (brief 9.6).
        VStack(alignment: .leading, spacing: 8) {
            if typeSize.isAccessibilitySize {
                VStack(alignment: .leading, spacing: 2) {
                    Text(label ?? control.label).font(.studio(.body)).foregroundStyle(Palette.text1)
                    valueEditor
                }
            } else {
                HStack {
                    Text(label ?? control.label).font(.studio(.body)).foregroundStyle(Palette.text1)
                    Spacer(minLength: 8)
                    valueEditor
                }
            }
            Slider(value: binding, in: range, step: step)
                .tint(Palette.controlOn)
        }
        .frame(minHeight: 56)
    }

    private var valueEditor: some View {
        NumericValueEditor(text: ControlNumber.format(value, step: step)) { parsed in
            model.setValue(control: control, value: .number(ControlNumber.snap(parsed, to: range, step: step)))
        }
    }

    private var value: Double { control.value.numberValue ?? range.lowerBound }

    private var binding: Binding<Double> {
        Binding(
            get: { Swift.min(Swift.max(value, range.lowerBound), range.upperBound) },
            set: { model.setValue(control: control, value: .number($0)) }
        )
    }
}

struct NumberFieldRow: View {
    @Bindable var model: StudioModel
    let control: Control
    var label: String? = nil

    var body: some View {
        HStack {
            Text(label ?? control.label).font(.studio(.body)).foregroundStyle(Palette.text1)
            Spacer(minLength: 8)
            NumericValueEditor(text: ControlNumber.format(value, step: control.step)) { parsed in
                model.setValue(control: control, value: .number(clamped(parsed)))
            }
        }
        .frame(minHeight: 44)
    }

    private var value: Double { control.value.numberValue ?? 0 }

    private func clamped(_ number: Double) -> Double {
        guard let min = control.min, let max = control.max, max > min else { return number }
        return Swift.min(Swift.max(number, min), max)
    }
}

struct StepperRow: View {
    @Bindable var model: StudioModel
    let control: Control
    let range: ClosedRange<Double>
    let step: Double
    var label: String? = nil

    var body: some View {
        HStack(spacing: 12) {
            Text(label ?? control.label).font(.studio(.body)).foregroundStyle(Palette.text1)
            Spacer(minLength: 8)
            NumericValueEditor(
                text: ControlNumber.format(value, step: step),
                keyboard: .numberPad,
                width: 90
            ) { parsed in
                model.setValue(control: control, value: .number(ControlNumber.snap(parsed, to: range, step: step)))
            }
            Stepper("", value: binding, in: range, step: step)
                .labelsHidden()
                .accessibilityLabel(label ?? control.label)
        }
        .frame(minHeight: 44)
    }

    private var value: Double {
        Swift.min(Swift.max(control.value.numberValue ?? range.lowerBound, range.lowerBound), range.upperBound)
    }

    private var binding: Binding<Double> {
        Binding(
            get: { value },
            set: { model.setValue(control: control, value: .number($0)) }
        )
    }
}

struct BooleanRow: View {
    @Bindable var model: StudioModel
    let control: Control
    var label: String? = nil

    var body: some View {
        Toggle(label ?? control.label, isOn: Binding(
            get: { control.value.boolValue ?? false },
            set: { model.setValue(control: control, value: .bool($0)) }
        ))
        .font(.studio(.body))
        .foregroundStyle(Palette.text1)
        .tint(Palette.accent)
        .frame(minHeight: 44)
    }
}

/// A tap-to-type numeric value: shows the formatted number, becomes a field while editing.
struct NumericValueEditor: View {
    let text: String
    var font: Font = .numeric
    var color: Color = Palette.text2
    var keyboard: UIKeyboardType = .decimalPad
    var width: CGFloat = 110
    let commit: (Double) -> Void

    @State private var editing = false
    @State private var draft = ""
    @FocusState private var focused: Bool

    var body: some View {
        if editing {
            TextField("", text: $draft)
                .font(font)
                .foregroundStyle(Palette.text1)
                .keyboardType(keyboard)
                .multilineTextAlignment(.trailing)
                .frame(width: width)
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
            Text(text)
                .font(font)
                .foregroundStyle(color)
                .onTapGesture {
                    draft = text
                    editing = true
                }
        }
    }

    private func finish() {
        if let parsed = Double(draft.trimmingCharacters(in: .whitespaces)) {
            commit(parsed)
        }
        editing = false
    }
}

// MARK: - Aspect ratio row (design spec 4.3.1)

struct AspectRatioRow: View {
    @Bindable var model: StudioModel
    let width: Control
    let height: Control

    var body: some View {
        RatioMenu(model: model, width: width, height: height) { current in
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Aspect ratio").font(.studio(.footnote)).foregroundStyle(Palette.text3)
                    Text(current).font(.studio(.body)).foregroundStyle(Palette.text1)
                }
                Spacer(minLength: 8)
                Image(systemName: "chevron.up.chevron.down")
                    .font(.studio(.caption2))
                    .foregroundStyle(Palette.text3)
            }
            .frame(minHeight: 52)
            .contentShape(.rect)
        }
        .accessibilityLabel("Aspect ratio")
    }
}

/// A menu of common ratios for a width and height pair. It keeps the current long edge,
/// rounds both sides to multiples of 64 and stays in range.
struct RatioMenu<Label: View>: View {
    @Bindable var model: StudioModel
    let width: Control
    let height: Control
    @ViewBuilder var label: (String) -> Label
    @State private var applied = 0

    struct Ratio: Identifiable {
        var name: String
        var width: Double
        var height: Double
        var id: String { name }
    }

    static var ratios: [Ratio] {
        [
            Ratio(name: "1:1", width: 1, height: 1),
            Ratio(name: "4:3", width: 4, height: 3),
            Ratio(name: "3:4", width: 3, height: 4),
            Ratio(name: "2:3", width: 2, height: 3),
            Ratio(name: "3:2", width: 3, height: 2),
            Ratio(name: "16:9", width: 16, height: 9),
            Ratio(name: "9:16", width: 9, height: 16),
        ]
    }

    var body: some View {
        Menu {
            ForEach(Self.ratios) { ratio in
                Button {
                    apply(ratio)
                } label: {
                    if ratio.name == current {
                        SwiftUI.Label(ratio.name, systemImage: "checkmark")
                    } else {
                        Text(ratio.name)
                    }
                }
            }
        } label: {
            label(current)
        }
        .accessibilityValue("\(current), \(Int(widthValue)) by \(Int(heightValue))")
        .sensoryFeedback(.selection, trigger: applied)
    }

    private var widthValue: Double { width.value.numberValue ?? 1024 }
    private var heightValue: Double { height.value.numberValue ?? 1024 }

    private var current: String {
        guard widthValue > 0, heightValue > 0 else { return "Custom" }
        let value = widthValue / heightValue
        return Self.ratios.first { abs(value / ($0.width / $0.height) - 1) < 0.03 }?.name ?? "Custom"
    }

    private func apply(_ ratio: Ratio) {
        let long = max(widthValue, heightValue)
        var newWidth = long
        var newHeight = long
        if ratio.width >= ratio.height {
            newHeight = long * ratio.height / ratio.width
        } else {
            newWidth = long * ratio.width / ratio.height
        }
        newWidth = clamp(roundedTo64(newWidth), to: ControlRange.size(width))
        newHeight = clamp(roundedTo64(newHeight), to: ControlRange.size(height))
        model.setValue(control: model.control(id: width.id) ?? width, value: .number(newWidth))
        model.setValue(control: model.control(id: height.id) ?? height, value: .number(newHeight))
        applied += 1
    }

    private func roundedTo64(_ value: Double) -> Double {
        max(64, (value / 64).rounded() * 64)
    }

    private func clamp(_ value: Double, to range: ClosedRange<Double>) -> Double {
        Swift.min(Swift.max(value, range.lowerBound), range.upperBound)
    }
}

// MARK: - Number formatting

enum ControlNumber {
    static func format(_ number: Double, step: Double? = nil) -> String {
        if let step, step > 0, step < 1 { return String(format: "%.2f", number) }
        if step == nil, number != number.rounded() { return String(format: "%.2f", number) }
        return String(format: "%.0f", number)
    }

    /// Clamps into the range and snaps to the step, the way a slider commit does.
    static func snap(_ number: Double, to range: ClosedRange<Double>, step: Double) -> Double {
        let clamped = Swift.min(Swift.max(number, range.lowerBound), range.upperBound)
        guard step > 0 else { return clamped }
        let snapped = (clamped / step).rounded() * step
        return Swift.min(Swift.max(snapped, range.lowerBound), range.upperBound)
    }
}

// MARK: - Grouping (design spec 4.3.1)

enum ControlGrouping {
    static let modelKeys: Set<String> = ["ckpt_name", "unet_name", "clip_name", "clip_name1", "clip_name2", "vae_name", "model_name"]
    static let sizeKeys: Set<String> = ["width", "height", "batch_size"]
    static let seedKeys: Set<String> = ["seed", "noise_seed"]

    struct Lora: Identifiable {
        var name: Control
        var strengths: [Control]
        var id: String { name.nodeId }
    }

    struct Size {
        var width: Control
        var height: Control
        var batch: Control?
    }

    struct Sampling {
        var size: Size?
        var numbers: [Control] = []
        var choices: [Control] = []
        var seed: Control?
        var booleans: [Control] = []
        var more: [Control] = []
    }

    /// The Model card: checkpoint, UNet, text encoders and VAE, never a LoRA name.
    static func modelControls(_ controls: [Control]) -> [Control] {
        controls.filter { modelKeys.contains($0.key) }
    }

    static let primaryModelKeys: Set<String> = ["ckpt_name", "unet_name", "model_name"]

    /// The model files a run is named by: checkpoint, UNet or diffusion model.
    static func primaryModelControls(_ controls: [Control]) -> [Control] {
        controls.filter { primaryModelKeys.contains($0.key) }
    }

    /// Text encoders and VAE, which live under Advanced.
    static func encoderControls(_ controls: [Control]) -> [Control] {
        controls.filter { modelKeys.contains($0.key) && !primaryModelKeys.contains($0.key) }
    }

    /// One entry per node with a `lora_name` control. Its strength controls belong to this card.
    static func loras(_ controls: [Control]) -> [Lora] {
        controls.filter { $0.key == "lora_name" }
            .map { name in
                let strengths = controls.filter {
                    $0.nodeId == name.nodeId && $0.kind == .number && $0.key.contains("strength")
                }
                .sorted { strengthRank($0.key) < strengthRank($1.key) }
                return Lora(name: name, strengths: strengths)
            }
            .sorted { $0.id < $1.id }
    }

    static func sampling(_ controls: [Control]) -> Sampling {
        let loraNodes = Set(controls.filter { $0.key == "lora_name" }.map(\.nodeId))
        func isLoraPart(_ control: Control) -> Bool {
            guard loraNodes.contains(control.nodeId) else { return false }
            return control.key == "lora_name" || (control.kind == .number && control.key.contains("strength"))
        }

        var groups = Sampling()
        let width = controls.first { $0.key == "width" && $0.kind == .number }
        let height = controls.first { $0.key == "height" && $0.kind == .number }
        if let width, let height {
            groups.size = Size(width: width, height: height, batch: controls.first { $0.key == "batch_size" && $0.kind == .number })
        }

        groups.numbers = controls.filter {
            $0.group == .sampling && $0.kind == .number
                && !modelKeys.contains($0.key) && !isLoraPart($0)
                && !sizeKeys.contains($0.key) && !seedKeys.contains($0.key)
        }
        .sorted { (numberRank($0.key), $0.label, $0.id) < (numberRank($1.key), $1.label, $1.id) }

        groups.choices = controls.filter {
            $0.group == .sampling && $0.kind == .select && !modelKeys.contains($0.key) && !isLoraPart($0)
        }
        .sorted { (choiceRank($0.key), $0.label, $0.id) < (choiceRank($1.key), $1.label, $1.id) }

        groups.seed = controls.first { seedKeys.contains($0.key) && $0.kind == .number && !isLoraPart($0) }

        groups.booleans = controls.filter {
            $0.group == .sampling && $0.kind == .boolean && !isLoraPart($0)
        }

        var shown = Set<String>()
        if let size = groups.size {
            shown.insert(size.width.id)
            shown.insert(size.height.id)
            if let batch = size.batch { shown.insert(batch.id) }
        }
        shown.formUnion(groups.numbers.map(\.id))
        shown.formUnion(groups.choices.map(\.id))
        shown.formUnion(groups.booleans.map(\.id))
        if let seed = groups.seed { shown.insert(seed.id) }

        groups.more = controls.filter { control in
            guard [.number, .select, .boolean].contains(control.kind) else { return false }
            guard control.group != .prompt else { return false }
            guard !modelKeys.contains(control.key), !isLoraPart(control) else { return false }
            guard !sizeKeys.contains(control.key) else { return false }
            return !shown.contains(control.id)
        }
        return groups
    }

    private static func strengthRank(_ key: String) -> Int {
        if key.contains("model") { return 0 }
        if key.contains("clip") { return 1 }
        return 2
    }

    private static func numberRank(_ key: String) -> Int {
        if key == "steps" { return 0 }
        if key == "cfg" { return 1 }
        return 2
    }

    private static func choiceRank(_ key: String) -> Int {
        if key.hasPrefix("sampler") { return 0 }
        if key.hasPrefix("scheduler") { return 1 }
        return 2
    }
}

// MARK: - Ranges (design spec 6.5)

enum ControlRange {
    /// Slider range and step, or nil when the control should be typed instead.
    /// Known sampling keys use the spec's range, clamped to what the workflow declares.
    static func slider(for control: Control) -> (range: ClosedRange<Double>, step: Double)? {
        if let preferred = preferred[control.key] {
            return (clamped(preferred.range, to: control), preferred.step)
        }
        guard let min = control.min, let max = control.max, max > min, max - min <= 10_000 else { return nil }
        let declared = control.step ?? 1
        return (min...max, declared > 0 ? declared : 1)
    }

    static func size(_ control: Control) -> ClosedRange<Double> {
        let lower = max(8, control.min ?? 64)
        let upper = control.max ?? 8192
        return lower < upper ? lower...upper : lower...(lower + 64)
    }

    static func batch(_ control: Control) -> ClosedRange<Double> {
        1...min(max(1, control.max ?? 16), 16)
    }

    /// -2 to 2, or the workflow's declared range when it is tighter.
    static func loraStrength(_ control: Control) -> ClosedRange<Double> {
        let lower = max(-2, control.min ?? -2)
        let upper = min(2, control.max ?? 2)
        return lower < upper ? lower...upper : -2...2
    }

    private static let preferred: [String: (range: ClosedRange<Double>, step: Double)] = [
        "steps": (1...150, 1),
        "cfg": (1...30, 0.5),
        "denoise": (0...1, 0.01),
        "guidance": (0...30, 0.5),
    ]

    private static func clamped(_ range: ClosedRange<Double>, to control: Control) -> ClosedRange<Double> {
        let lower = max(range.lowerBound, control.min ?? range.lowerBound)
        let upper = min(range.upperBound, control.max ?? range.upperBound)
        return lower < upper ? lower...upper : range
    }
}
