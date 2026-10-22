import SwiftUI
import UIKit

// MARK: - LoRA card (design spec 6.2)

struct LoraCard: View {
    @Bindable var model: StudioModel
    let nameControl: Control

    var body: some View {
        Card {
            VStack(spacing: 12) {
                header
                if isOn {
                    VStack(spacing: 12) {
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

    private var isOn: Bool {
        !(model.workflow?.bypassed.contains(nodeId) ?? false)
    }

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

    private var header: some View {
        HStack(spacing: 8) {
            ChoiceTrigger(model: model, control: nameControl) {
                HStack(spacing: 4) {
                    Text(displayName)
                        .font(.headline)
                        .foregroundStyle(isOn ? Palette.text1 : Palette.text3)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    Image(systemName: nameControl.needsChoiceList ? "chevron.right" : "chevron.up.chevron.down")
                        .font(.caption2)
                        .foregroundStyle(Palette.text3)
                }
                .contentShape(.rect)
            }
            Spacer(minLength: 8)
            Toggle("", isOn: enabled)
                .labelsHidden()
                .tint(Palette.controlOn)
                .accessibilityLabel("\(displayName), LoRA")
        }
        .frame(minHeight: 52)
        .sensoryFeedback(.selection, trigger: isOn)
    }

    /// The off value is the workflow's `bypassed` list, not a zero strength.
    private var enabled: Binding<Bool> {
        Binding(
            get: { isOn },
            set: { on in
                var bypassed = model.workflow?.bypassed ?? []
                if on {
                    bypassed.removeAll { $0 == nodeId }
                } else if !bypassed.contains(nodeId) {
                    bypassed.append(nodeId)
                }
                model.workflow?.bypassed = bypassed
            }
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

    var body: some View {
        VStack(spacing: 8) {
            HStack {
                Text(title).font(.footnote).foregroundStyle(Palette.text3)
                Spacer(minLength: 8)
                NumericValueEditor(
                    text: ControlNumber.format(value, step: Self.step),
                    font: .footnote.monospacedDigit()
                ) { parsed in
                    model.setValue(control: control, value: .number(ControlNumber.snap(parsed, to: range, step: Self.step)))
                }
            }
            Slider(value: binding, in: range, step: Self.step)
                .tint(Palette.controlOn)
                .accessibilityLabel(accessibilityLabel)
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
