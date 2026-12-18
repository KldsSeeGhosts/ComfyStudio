import SwiftUI

// MARK: - Edited indicator

/// A small chip in the header when the draft differs from the saved workflow, or when an
/// earlier draft of this workflow can be restored. It opens the draft details. The field
/// list is read after typing settles, never on every keystroke.
struct DraftStatusChip: View {
    @Bindable var model: StudioModel
    /// The user's text size; the chip caps its own type below it.
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var fields: [String] = []
    @State private var open = false

    var body: some View {
        // A zero-size anchor keeps the task alive while the chip itself is hidden.
        ZStack {
            Color.clear.frame(width: 0, height: 0).accessibilityHidden(true)
            if !fields.isEmpty || model.hasStashedDraft {
                Button { open = true } label: {
                    // An icon at accessibility sizes leaves the workflow name its room.
                    Group {
                        if typeSize.isAccessibilitySize {
                            Image(systemName: fields.isEmpty ? "clock.arrow.circlepath" : "pencil")
                        } else {
                            HStack(spacing: 5) {
                                Circle()
                                    .fill(fields.isEmpty ? Palette.text3 : Palette.accentText)
                                    .frame(width: 6, height: 6)
                                Text(fields.isEmpty ? "Earlier draft" : "Edited")
                                    .lineLimit(1)
                                    .fixedSize()
                            }
                        }
                    }
                    .font(.studio(.footnote, strong: true))
                    .foregroundStyle(fields.isEmpty ? Palette.text2 : Palette.accentText)
                    .padding(.horizontal, 10)
                    .frame(height: 28)
                    .background(fields.isEmpty ? Palette.fill2 : Palette.accentWash, in: .capsule)
                    .frame(minHeight: 44)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .dynamicTypeSize(...DynamicTypeSize.xLarge)
                .accessibilityLabel(fields.isEmpty ? "Earlier draft available" : "Edited")
                .accessibilityValue(fields.isEmpty ? "" : "Changed from saved: \(fields.map { $0.lowercased() }.joined(separator: ", "))")
                .accessibilityHint("Shows what the next run uses, and how to reset or run as saved")
                .transition(.opacity.combined(with: .scale(scale: 0.9)))
            }
        }
        .animation(Motion.snappy, value: fields.isEmpty)
        .task(id: "\(model.draftRevision)-\(model.workflowName)") {
            try? await Task.sleep(for: .milliseconds(250))
            guard !Task.isCancelled else { return }
            fields = model.editedFieldsVsSaved
        }
        .sheet(isPresented: $open) {
            DraftDetailsSheet(model: model)
                .presentationDetents([.medium, .large])
                .presentationDragIndicator(.visible)
                .presentationBackground(Palette.ground)
        }
    }
}

// MARK: - Draft details

/// What changed from the saved workflow, what the next Generate will submit, and the ways
/// back: reset to saved, restore an earlier draft, or run the saved workflow once.
struct DraftDetailsSheet: View {
    @Bindable var model: StudioModel
    @Environment(\.dismiss) private var dismiss
    @State private var next: EffectiveRunSettings?
    @State private var nextError: String?
    @State private var computed = false
    @State private var confirmReset = false

    var body: some View {
        NavigationStack {
            List {
                Section {
                    let fields = model.editedFieldsVsSaved
                    if fields.isEmpty {
                        Text(model.hasSavedBaseline ? "Matches the saved workflow." : "No saved copy to compare with.")
                            .font(.studio(.subheadline))
                            .foregroundStyle(Palette.text2)
                    } else {
                        FlowChips(items: fields)
                            .padding(.vertical, 4)
                            .accessibilityElement(children: .combine)
                            .accessibilityLabel("Changed: \(fields.map { $0.lowercased() }.joined(separator: ", "))")
                    }
                } header: {
                    SectionLabel(text: "Changed from saved")
                }

                Section {
                    if model.hasStashedDraft {
                        Button {
                            model.restoreStashedDraft()
                        } label: {
                            Label("Restore earlier draft", systemImage: "clock.arrow.circlepath")
                        }
                        .frame(minHeight: 44)
                    }
                    Button(role: .destructive) {
                        confirmReset = true
                    } label: {
                        Label("Reset to saved", systemImage: "arrow.uturn.backward")
                    }
                    .frame(minHeight: 44)
                    .disabled(model.editedFieldsVsSaved.isEmpty)
                    .confirmationDialog("Reset the draft to the saved workflow?", isPresented: $confirmReset, titleVisibility: .visible) {
                        Button("Reset to saved", role: .destructive) { model.resetDraftToSaved() }
                    } message: {
                        Text("Prompt, model, LoRAs and every other edit go back to how \(model.workflowName) is saved. Nothing on the server changes.")
                    }
                    RunAsSavedButton(model: model, style: .row)
                } header: {
                    SectionLabel(text: "Draft")
                } footer: {
                    Text("Edits stay in this draft until you change them or reset to saved. Nothing here writes to the server.")
                        .font(.studio(.footnote))
                        .foregroundStyle(Palette.text3)
                }

                Section {
                    if !computed {
                        ProgressView().frame(maxWidth: .infinity)
                    } else if let next {
                        nextRows(next)
                    } else {
                        Label(nextError ?? "The next run could not be prepared.", systemImage: "exclamationmark.triangle")
                            .font(.studio(.subheadline))
                            .foregroundStyle(Palette.fault)
                    }
                } header: {
                    SectionLabel(text: "Next Generate")
                }
            }
            .listStyle(.insetGrouped)
            .scrollContentBackground(.hidden)
            .background(Palette.ground)
            .navigationTitle(model.workflowName.isEmpty ? "Draft" : model.workflowName)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
        // The prepared graph is built once per draft change while this sheet is open.
        .task(id: model.draftRevision) {
            next = model.effectiveNextRunSettings
            nextError = next == nil ? model.effectiveNextRunError : nil
            computed = true
        }
    }

    @ViewBuilder
    private func nextRows(_ next: EffectiveRunSettings) -> some View {
        detailRow("Prompt", next.promptText.isEmpty ? "No editable prompt" : next.promptText, lines: 4)
        if let negative = next.negativeText, !negative.isEmpty {
            detailRow("Avoid", negative, lines: 3)
        }
        if let file = next.model { detailRow("Model", LoraCard.displayName(file)) }
        if let size = next.size { detailRow("Size", size) }
        detailRow("LoRAs", next.loras.isEmpty ? "None on" : next.loras.map(Self.loraLine).joined(separator: "\n"), lines: 6)
        ForEach(next.samplers, id: \.self) { sampler in
            detailRow("Sampling", sampler, lines: 3)
        }
        detailRow("Seed", seedText(next.seedMode))
        detailRow("Output", outputText)
        detailRow("Runs", model.runCount == 1 ? "1 run per Generate" : "\(model.runCount) runs per Generate")
    }

    /// "style/x.safetensors @ 0.3" reads as "x, strength 0.3", the value the run uses.
    static func loraLine(_ entry: String) -> String {
        let parts = entry.components(separatedBy: " @ ")
        let name = LoraCard.displayName(ChoiceNames.base(parts[0]))
        return parts.count > 1 ? "\(name), strength \(parts[1])" : name
    }

    private func detailRow(_ title: String, _ value: String, lines: Int = 2) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.studio(.footnote)).foregroundStyle(Palette.text3)
            Text(value)
                .font(.studio(.subheadline))
                .foregroundStyle(Palette.text1)
                .lineLimit(lines)
                .textSelection(.enabled)
        }
        .padding(.vertical, 2)
        .accessibilityElement(children: .combine)
    }

    private func seedText(_ mode: PromptTransform.SeedMode) -> String {
        switch mode {
        case .random: "New random seed each run"
        case .fixed: "Same seed as shown in Seed"
        case .increment: "Seed goes up by one each run"
        }
    }

    private var outputText: String {
        switch model.settings.outputMode {
        case .workflow: "Follows the workflow"
        case .save: "Always saved"
        case .preview: "Preview only, not saved"
        }
    }
}

/// Field names as quiet chips that wrap.
struct FlowChips: View {
    let items: [String]

    var body: some View {
        FlowLayout(spacing: 6) {
            ForEach(items, id: \.self) { item in
                Text(item)
                    .font(.studio(.footnote, strong: true))
                    .foregroundStyle(Palette.text1)
                    .padding(.horizontal, 9)
                    .frame(minHeight: 26)
                    .background(Palette.fill2, in: .capsule)
            }
        }
    }
}

/// Lays children left to right and wraps to a new line when the row is full.
struct FlowLayout: Layout {
    var spacing: CGFloat = 6

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let rows = arrange(width: proposal.width ?? .infinity, subviews: subviews)
        let height = rows.last.map { $0.y + $0.height } ?? 0
        let width = rows.map(\.width).max() ?? 0
        return CGSize(width: proposal.width ?? width, height: height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for row in arrange(width: bounds.width, subviews: subviews) {
            var x = bounds.minX
            for index in row.indices {
                let size = subviews[index].sizeThatFits(.unspecified)
                subviews[index].place(at: CGPoint(x: x, y: bounds.minY + row.y), proposal: ProposedViewSize(size))
                x += size.width + spacing
            }
        }
    }

    private struct Row { var indices: [Int] = []; var y: CGFloat = 0; var width: CGFloat = 0; var height: CGFloat = 0 }

    private func arrange(width: CGFloat, subviews: Subviews) -> [Row] {
        var rows: [Row] = []
        var row = Row()
        for index in subviews.indices {
            let size = subviews[index].sizeThatFits(.unspecified)
            let next = row.indices.isEmpty ? size.width : row.width + spacing + size.width
            if next > width, !row.indices.isEmpty {
                rows.append(row)
                row = Row(y: row.y + row.height + spacing)
            }
            row.width = row.indices.isEmpty ? size.width : row.width + spacing + size.width
            row.height = max(row.height, size.height)
            row.indices.append(index)
        }
        if !row.indices.isEmpty { rows.append(row) }
        return rows
    }
}

// MARK: - Run as saved

/// Runs the workflow once exactly as saved on the server, after saying so. Disabled with
/// the reason while it cannot run, and while Auto is on so it never adds a run to Auto's.
struct RunAsSavedButton: View {
    enum Style { case row, compact }

    @Bindable var model: StudioModel
    var style: Style = .compact
    @State private var confirm = false

    /// Why the saved run is unavailable right now, Auto first.
    static func blockedReason(_ model: StudioModel) -> String? {
        if model.auto { return "Turn off Auto first, so a saved run does not add to Auto's runs." }
        return model.runAsSavedDisabledReason
    }

    var body: some View {
        let reason = Self.blockedReason(model)
        Group {
            switch style {
            case .row:
                Button { confirm = true } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        Label("Run once as saved", systemImage: "doc.badge.clock")
                        Text(reason ?? "One run of the saved workflow. Your draft stays as it is.")
                            .font(.studio(.footnote))
                            .foregroundStyle(Palette.text3)
                            .padding(.leading, 30)
                    }
                    .frame(minHeight: 44, alignment: .leading)
                }
            case .compact:
                Button { confirm = true } label: {
                    Image(systemName: "doc.badge.clock")
                        .font(.system(size: 15, weight: .medium))
                        .foregroundStyle(reason == nil ? Palette.text2 : Palette.text4)
                        .frame(width: 44, height: 44)
                        .background(Palette.fill2, in: .circle)
                        .contentShape(.circle)
                }
                .buttonStyle(.plain)
            }
        }
        .disabled(reason != nil)
        .accessibilityLabel("Run once as saved")
        .accessibilityHint(reason ?? "Queues one run of \(model.workflowName) exactly as saved. Your draft is not used and stays as it is.")
        .runAsSavedConfirmation(model: model, isPresented: $confirm)
    }
}

/// The one confirmation before a saved run, shared by the Run as saved button and
/// Generate's accessibility action. Its button rechecks the gate, so Auto turned on meanwhile blocks it.
struct RunAsSavedConfirmation: ViewModifier {
    @Bindable var model: StudioModel
    @Binding var isPresented: Bool
    @State private var ran = 0

    func body(content: Content) -> some View {
        content
            .sensoryFeedback(.impact(flexibility: .soft), trigger: ran)
            .confirmationDialog("Run \(model.workflowName) as saved?", isPresented: $isPresented, titleVisibility: .visible) {
                Button("Run once as saved") {
                    guard RunAsSavedButton.blockedReason(model) == nil else { return }
                    ran += 1
                    Task { await model.runAsSaved() }
                }
                .disabled(RunAsSavedButton.blockedReason(model) != nil)
            } message: {
                Text("Queues exactly one run of the workflow as it is saved on the server. Your edits, LoRA switches, seed mode, run count and output setting are not used, and your draft stays as it is.")
            }
    }
}

extension View {
    func runAsSavedConfirmation(model: StudioModel, isPresented: Binding<Bool>) -> some View {
        modifier(RunAsSavedConfirmation(model: model, isPresented: isPresented))
    }
}
