import SwiftUI
import UIKit

// MARK: - LoRA card (design spec 6.2)

struct LoraCard: View {
    @Bindable var model: StudioModel
    let nameControl: Control

    var body: some View {
        Card {
            VStack(spacing: 8) {
                header
                if isOn && !strengths.isEmpty {
                    VStack(spacing: 4) {
                        ForEach(strengths) { control in
                            LoraStrengthRow(model: model, control: control, name: displayName)
                        }
                    }
                    .transition(.opacity)
                }
            }
        }
        .animation(Motion.snappy, value: isOn)
        .accessibilityElement(children: .contain)
        .contextMenu {
            Button {
                resetStrengths()
            } label: {
                Label("Reset strength", systemImage: "arrow.counterclockwise")
            }
            Button {
                UIPasteboard.general.string = nameControl.value.stringValue ?? ""
            } label: {
                Label("Copy name", systemImage: "doc.on.doc")
            }
        }
    }

    private var nodeId: String { nameControl.nodeId }

    private var isOn: Bool { model.loraIsOn(nodeId) }

    /// The strength controls on this LoRA's node, in Model, Text encoder order.
    private var strengths: [Control] {
        ControlGrouping.loras(model.controls)
            .first { $0.id == nodeId }?
            .strengths ?? []
    }

    private var displayName: String {
        Self.displayName(nameControl.value.stringValue ?? "LoRA")
    }

    /// The file name without its folder or `.safetensors` extension.
    static func displayName(_ name: String) -> String {
        let base = ChoiceNames.base(name)
        guard base.lowercased().hasSuffix(".safetensors") else { return base }
        return String(base.dropLast(".safetensors".count))
    }

    /// The trigger this LoRA is known to need, from the shared table only; nil when unknown.
    private var knownTrigger: String? {
        PromptHead.loraTrigger(nameControl.value.stringValue ?? "")
    }

    private var header: some View {
        HStack(spacing: 10) {
            Toggle("", isOn: enabled)
                .labelsHidden()
                .tint(Palette.accent)
                .accessibilityLabel("\(displayName), LoRA")
                .accessibilityValue(isOn ? "On, strength \(strengthSummary)" : "Off")
            ChoiceTrigger(model: model, control: nameControl) {
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 4) {
                        Text(displayName)
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(isOn ? Palette.text1 : Palette.text3)
                            .lineLimit(2)
                            .truncationMode(.middle)
                        if !nameControl.choiceNames.isEmpty {
                            Image(systemName: nameControl.needsChoiceList ? "chevron.right" : "chevron.up.chevron.down")
                                .font(.caption2)
                                .foregroundStyle(Palette.text3)
                        }
                    }
                    if let knownTrigger {
                        Text("Trigger \(knownTrigger)")
                            .font(.caption.monospaced())
                            .foregroundStyle(Palette.text3)
                            .accessibilityLabel("Trigger word \(knownTrigger), added to the prompt while on")
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(.rect)
            }
            .accessibilityHint("Choose another LoRA file")
            Text(isOn ? strengthSummary : "Off")
                .font(.subheadline.monospacedDigit())
                .foregroundStyle(isOn ? Palette.text2 : Palette.text3)
                .accessibilityHidden(true)
        }
        .frame(minHeight: 44)
        .sensoryFeedback(.selection, trigger: isOn)
    }

    /// One number when every strength matches, else model and text encoder in that order.
    private var strengthSummary: String {
        let values = strengths.compactMap { $0.value.numberValue }
        guard let first = values.first else { return "On" }
        if values.allSatisfy({ $0 == first }) { return ControlNumber.format(first, step: 0.05) }
        return values.map { ControlNumber.format($0, step: 0.05) }.joined(separator: " / ")
    }

    /// The off value is the workflow's `bypassed` list, not a zero strength. A known
    /// trigger follows the switch in the prompt's head (`StudioModel.setLora`).
    private var enabled: Binding<Bool> {
        Binding(
            get: { isOn },
            set: { on in model.setLora(nodeId: nodeId, on: on) }
        )
    }

    private func resetStrengths() {
        for control in strengths {
            model.setValue(control: control, value: .number(1))
        }
    }
}

// MARK: - Strength row (design spec 6.2)

private struct LoraStrengthRow: View {
    @Bindable var model: StudioModel
    let control: Control
    let name: String

    static let step: Double = 0.05

    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let layout = typeSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 4))
            : AnyLayout(HStackLayout(spacing: 10))
        layout {
            Text(title)
                .font(.footnote)
                .foregroundStyle(Palette.text3)
                .frame(minWidth: typeSize.isAccessibilitySize ? nil : 84, alignment: .leading)
            Slider(value: binding, in: range, step: Self.step)
                .tint(Palette.controlOn)
                .accessibilityLabel(accessibilityLabel)
                .accessibilityValue(ControlNumber.format(value, step: Self.step))
            NumericValueEditor(
                text: ControlNumber.format(value, step: Self.step),
                font: .footnote.monospacedDigit(),
                width: 48
            ) { parsed in
                model.setValue(control: control, value: .number(ControlNumber.snap(parsed, to: range, step: Self.step)))
            }
            .frame(minWidth: 40, minHeight: 44, alignment: .trailing)
        }
    }

    private var title: String {
        if control.key.contains("model") { return "Model" }
        if control.key.contains("clip") { return "Text encoder" }
        if control.key == "strength" { return "Strength" }
        return control.label
    }

    private var accessibilityLabel: String {
        title == "Strength" ? "\(name) strength" : "\(name) \(title.lowercased()) strength"
    }

    private var range: ClosedRange<Double> { ControlRange.loraStrength(control) }

    private var value: Double {
        Swift.min(Swift.max(control.value.numberValue ?? 1, range.lowerBound), range.upperBound)
    }

    private var binding: Binding<Double> {
        Binding(
            get: { value },
            set: { model.setValue(control: control, value: .number($0)) }
        )
    }
}
