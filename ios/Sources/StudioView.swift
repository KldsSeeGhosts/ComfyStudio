import SwiftUI

// MARK: - Studio (design spec section 4.3)

struct StudioView: View {
    @Bindable var model: StudioModel
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var tab = 0
    @State private var viewerActive = false

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                Well(model: model)
                    .frame(height: wellHeight)
                    .padding(.horizontal, 16)
                StatusLine(model: model)
                    .padding(.horizontal, 16)
                Picker("Controls", selection: $tab) {
                    Text("Prompt").tag(0)
                    Text("Model").tag(1)
                    Text("Sampling").tag(2)
                }
                .pickerStyle(.segmented)
                .padding(.horizontal, 16)
                .padding(.vertical, 12)
                ControlsArea(model: model, tab: $tab)
                .safeAreaInset(edge: .bottom) {
                    Dock(model: model)
                        .padding(.horizontal, 16)
                        .padding(.bottom, 8)
                }
            }
            .navigationTitle(model.workflowName.isEmpty ? "Comfy Studio" : model.workflowName)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .principal) {
                    workflowMenu
                }
                ToolbarItem(placement: .topBarTrailing) {
                    ConnectionButton(model: model)
                }
            }
            .navigationDestination(isPresented: $viewerActive) {
                ViewerView(model: model)
            }
        }
    }

    private var wellHeight: CGFloat {
        if typeSize.isAccessibilitySize { return 180 }
        return 300
    }

    private var workflowMenu: some View {
        Menu {
            ForEach(model.workflowList, id: \.self) { name in
                Button {
                    Task { await model.loadWorkflow(name: name) }
                } label: {
                    if name == model.workflowName {
                        Label(name, systemImage: "checkmark")
                    } else {
                        Text(name)
                    }
                }
            }
        } label: {
            HStack(spacing: 4) {
                Text(model.workflowName.isEmpty ? "Choose workflow" : model.workflowName)
                    .font(.headline)
                    .lineLimit(1)
                Image(systemName: "chevron.up.chevron.down")
                    .font(.caption2)
                    .foregroundStyle(Palette.ink3)
            }
        }
    }
}

// MARK: - Well (design spec sections 4.3.1, 5)

struct Well: View {
    @Bindable var model: StudioModel

    var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 28, style: .continuous)
                .fill(Palette.well)
            if let image = model.latestImage {
                Image(uiImage: image)
                    .resizable()
                    .aspectRatio(contentMode: .fit)
                    .clipShape(.rect(cornerRadius: 10, style: .continuous))
                    .padding(16)
                    .animation(Motion.easeOut, value: image)
            } else if model.runState == .running {
                VStack(spacing: 8) {
                    Image(systemName: "sparkle")
                        .font(.system(size: 28))
                        .foregroundStyle(Palette.spark)
                        .symbolEffect(.breathe)
                    Text(model.progressNodeTitle ?? "Waiting for the first preview")
                        .font(.footnote)
                        .foregroundStyle(Palette.onWellDim)
                }
            } else {
                VStack(spacing: 6) {
                    Text("Your next image appears here")
                        .font(.displayM)
                        .foregroundStyle(Palette.onWell)
                    Text("832 × 1216")
                        .font(.footnote.monospacedDigit())
                        .foregroundStyle(Palette.onWellDim)
                }
                .padding(10)
                .overlay(
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .strokeBorder(style: StrokeStyle(lineWidth: 1.5, dash: [6, 4]))
                        .foregroundStyle(.white.opacity(0.18))
                        .padding(16)
                )
            }
            if model.isRunning {
                VStack {
                    Spacer()
                    ProgressView(value: model.progress)
                        .progressViewStyle(.linear)
                        .tint(Palette.spark)
                        .padding(.horizontal, 16)
                        .padding(.bottom, 12)
                }
            }
        }
        .frame(maxHeight: .infinity)
        .contentShape(.rect)
        .onTapGesture {}
    }
}

// MARK: - Status line (design spec 4.3.1)

struct StatusLine: View {
    @Bindable var model: StudioModel

    var body: some View {
        HStack(spacing: 6) {
            switch model.runState {
            case .idle:
                Text("Ready").font(.footnote).foregroundStyle(Palette.ink3)
            case .queued:
                Image(systemName: "clock").font(.caption).foregroundStyle(Palette.ink3)
                Text("Queued").font(.footnote).foregroundStyle(Palette.ink3)
            case .running:
                Text("Developing \(Int(model.progressValue)) / \(Int(model.progressMax))")
                    .font(.footnote.monospacedDigit())
                    .foregroundStyle(Palette.ink2)
                    .monospacedDigit()
            case .done:
                Image(systemName: "checkmark.circle.fill").font(.caption).foregroundStyle(Palette.ok)
                Text("Done").font(.footnote).foregroundStyle(Palette.ink2)
            case .failed:
                Image(systemName: "exclamationmark.triangle.fill").font(.caption).foregroundStyle(Palette.fault)
                Text(model.errorText ?? "Run failed").font(.footnote).foregroundStyle(Palette.fault)
                    .lineLimit(3)
            case .stopped:
                Text("Stopped").font(.footnote).foregroundStyle(Palette.ink3)
            }
            Spacer()
            if model.connection != .connected {
                Image(systemName: model.connection == .connecting ? "arrow.triangle.2.circlepath" : "wifi.slash")
                    .font(.caption)
                    .foregroundStyle(model.connection == .connecting ? Palette.warn : Palette.fault)
                Text("Not connected").font(.footnote).foregroundStyle(Palette.ink3)
            }
        }
        .frame(height: 28)
    }
}

// MARK: - Connection button (nav bar trailing)

struct ConnectionButton: View {
    @Bindable var model: StudioModel

    var body: some View {
        Button {
            Task { await model.connect() }
        } label: {
            switch model.connection {
            case .connected:
                Image(systemName: "circle.fill").font(.system(size: 10)).foregroundStyle(Palette.ok)
            case .connecting:
                Image(systemName: "arrow.triangle.2.circlepath").foregroundStyle(Palette.warn)
            case .offline:
                Image(systemName: "wifi.slash").foregroundStyle(Palette.fault)
            }
        }
        .accessibilityLabel("Server connection")
        .accessibilityValue(model.connection == .connected ? "Connected to \(model.serverName)" : model.connection.rawValue)
    }
}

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

// MARK: - Dock (design spec 6.1)

struct Dock: View {
    @Bindable var model: StudioModel

    var body: some View {
        HStack(spacing: 10) {
            generateControl
            autoButton
        }
    }

    private var generateControl: some View {
        Button {
            Task {
                if model.isRunning { await model.stop() }
                else { await model.generate() }
            }
        } label: {
            HStack(spacing: 8) {
                Image(systemName: model.isRunning ? "stop.fill" : "sparkle")
                Text(model.isRunning ? "Stop" : "Generate")
                    .font(.headline)
                if !model.isRunning && model.runCount > 1 {
                    Text("×\(model.runCount)")
                        .font(.numeric)
                        .opacity(0.75)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 20)
            .frame(height: 52)
            .frame(maxWidth: .infinity)
            .background(fill, in: .capsule)
            .foregroundStyle(model.isRunning ? Palette.parchment : .white)
        }
        .disabled(model.connection != .connected)
        .sensoryFeedback(.impact(flexibility: .soft), trigger: model.runState == .idle)
    }

    private var fill: Color {
        if model.connection != .connected { return Palette.linen }
        return model.isRunning ? Palette.ink : Palette.clay
    }

    private var autoButton: some View {
        Button {
            model.auto.toggle()
        } label: {
            Image(systemName: "arrow.triangle.2.circlepath")
                .font(.system(size: 20))
                .foregroundStyle(model.auto ? Palette.clayText : Palette.ink2)
                .frame(width: 52, height: 52)
                .background(model.auto ? Palette.clayWash : Palette.vellum, in: .circle)
        }
        .accessibilityLabel("Auto")
        .accessibilityValue(model.auto ? "On" : "Off")
        .accessibilityHint("Queues another run when the queue is empty.")
    }
}
