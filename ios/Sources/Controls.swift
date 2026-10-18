import SwiftUI

// MARK: - Controls area (Prompt / Model / Sampling)

struct ControlsArea: View {
    @Bindable var model: StudioModel
    @Binding var tab: Int

    var body: some View {
        ScrollView {
            VStack(spacing: 12) {
                switch tab {
                case 0: promptTab
                case 1: modelTab
                default: samplingTab
                }
            }
            .padding(.horizontal, 16)
            .padding(.bottom, 12)
            .animation(Motion.snappy, value: tab)
        }
        .scrollDismissesKeyboard(.interactively)
    }

    private var promptControls: [Control] {
        model.controls.filter { $0.group == .prompt }
    }

    private var promptTab: some View {
        ForEach(promptControls) { control in
            VStack(alignment: .leading, spacing: 8) {
                if control.label == "Negative prompt" {
                    Text("Avoid").font(.footnote).foregroundStyle(Palette.ink3)
                }
                PromptEditor(text: binding(for: control), negative: control.label == "Negative prompt")
            }
            .padding(16)
            .background(Palette.vellum, in: .rect(cornerRadius: 20, style: .continuous))
        }
    }

    private func binding(for control: Control) -> Binding<String> {
        Binding(
            get: { control.value.stringValue ?? "" },
            set: { model.setValue(control: control, value: .string($0)) }
        )
    }

    private var modelTab: some View {
        VStack(alignment: .leading, spacing: 12) {
            let modelControls = model.controls.filter {
                $0.group == .sampling && ["ckpt_name", "unet_name", "clip_name", "vae_name", "lora_name", "model_name"].contains($0.key)
            }
            if !modelControls.isEmpty {
                SectionLabel(text: "Model")
                ForEach(modelControls) { control in
                    ChoiceRow(model: model, control: control)
                }
            }
            let loras = model.controls.filter { $0.key == "lora_name" }
            if !loras.isEmpty {
                SectionLabel(text: "LoRAs", count: "\(loras.count)")
                ForEach(loras) { lora in
                    LoraCard(model: model, nameControl: lora)
                }
            }
        }
    }

    private var samplingTab: some View {
        VStack(alignment: .leading, spacing: 12) {
            SectionLabel(text: "Sampling")
            Card {
                VStack(spacing: 20) {
                    let sampling = model.controls.filter {
                        $0.group == .sampling && !["ckpt_name", "unet_name", "clip_name", "vae_name", "lora_name", "model_name"].contains($0.key) && $0.kind == .number
                    }
                    ForEach(sampling) { control in
                        SliderRow(model: model, control: control)
                    }
                    let choices = model.controls.filter {
                        $0.group == .sampling && $0.kind == .select && !["ckpt_name", "unet_name", "clip_name", "vae_name", "lora_name", "model_name"].contains($0.key)
                    }
                    ForEach(choices) { control in
                        ChoiceRow(model: model, control: control)
                    }
                }
            }
        }
    }
}

// MARK: - Slider row (design spec 6.5)

struct SliderRow: View {
    @Bindable var model: StudioModel
    let control: Control
    @State private var editing = false
    @State private var draft = ""

    var body: some View {
        VStack(spacing: 8) {
            HStack {
                Text(control.label).font(.body).foregroundStyle(Palette.ink)
                Spacer()
                if editing {
                    TextField("", text: $draft)
                        .font(.numeric)
                        .keyboardType(.decimalPad)
                        .multilineTextAlignment(.trailing)
                        .frame(width: 90)
                        .onSubmit(commit)
                        .submitLabel(.done)
                } else {
                    Text(format(value))
                        .font(.numeric)
                        .foregroundStyle(Palette.ink2)
                        .onTapGesture {
                            draft = format(value)
                            editing = true
                        }
                }
            }
            Slider(
                value: Binding(
                    get: { value },
                    set: { model.setValue(control: control, value: .number($0)) }
                ),
                in: range,
                step: control.step ?? 1
            )
            .tint(Palette.clayText)
        }
        .frame(minHeight: 64)
    }

    private var value: Double { control.value.numberValue ?? 0 }
    private var range: ClosedRange<Double> {
        (control.min ?? 0)...(control.max ?? 100)
    }

    private func format(_ number: Double) -> String {
        control.step.map { $0 < 1 } == true ? String(format: "%.2f", number) : String(Int(number))
    }

    private func commit() {
        if let parsed = Double(draft) {
            let clamped = min(max(parsed, range.lowerBound), range.upperBound)
            model.setValue(control: control, value: .number(clamped))
        }
        editing = false
    }
}

// MARK: - Choice row (design spec 6.5)

struct ChoiceRow: View {
    @Bindable var model: StudioModel
    let control: Control

    var body: some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(control.label).font(.footnote).foregroundStyle(Palette.ink3)
                Text(control.value.stringValue ?? "Not set")
                    .font(.body)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            Spacer()
            Menu {
                ForEach(choices, id: \.self) { choice in
                    Button {
                        model.setValue(control: control, value: .string(choice))
                    } label: {
                        if choice == control.value.stringValue ?? "" {
                            Label(choice, systemImage: "checkmark")
                        } else {
                            Text(choice)
                        }
                    }
                }
            } label: {
                Image(systemName: "chevron.up.chevron.down")
                    .font(.caption2)
                    .foregroundStyle(Palette.ink3)
                    .frame(minWidth: 44, minHeight: 44)
            }
        }
        .frame(minHeight: 52)
    }

    private var choices: [String] {
        (control.choices ?? []).compactMap(\.stringValue)
    }
}

// MARK: - LoRA card (design spec 6.2)

struct LoraCard: View {
    @Bindable var model: StudioModel
    let nameControl: Control

    var body: some View {
        Card {
            HStack {
                Text(nameControl.value.stringValue ?? "LoRA")
                    .font(.headline)
                    .lineLimit(1)
                    .truncationMode(.middle)
                Spacer()
                Toggle("", isOn: Binding(
                    get: { !(model.workflow?.bypassed.contains(nameControl.nodeId) ?? false) },
                    set: { on in
                        var bypassed = model.workflow?.bypassed ?? []
                        if on { bypassed.removeAll { $0 == nameControl.nodeId } }
                        else if !bypassed.contains(nameControl.nodeId) { bypassed.append(nameControl.nodeId) }
                        model.workflow?.bypassed = bypassed
                    }
                ))
                .labelsHidden()
                .tint(Palette.clayText)
            }
        }
    }
}
