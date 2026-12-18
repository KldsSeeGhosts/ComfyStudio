import SwiftUI

// MARK: - Workflow chooser (the one way to switch workflows on Create)

/// The header's workflow name. One tap opens the searchable chooser; while a switch loads it
/// shows the incoming name with a spinner.
struct WorkflowChooserButton: View {
    @Bindable var model: StudioModel
    @State private var open = false

    var body: some View {
        Button { open = true } label: {
            HStack(spacing: 6) {
                if model.pendingWorkflowName != nil {
                    ProgressView().controlSize(.small).tint(Palette.accentText)
                } else {
                    StudioMark().frame(width: 22, height: 22)
                }
                Text(title)
                    .font(.studio(.headline))
                    .foregroundStyle(Palette.text1)
                    .lineLimit(1)
                    .truncationMode(.middle)
                Image(systemName: "chevron.down")
                    .font(.studio(.caption2, strong: true))
                    .foregroundStyle(Palette.text3)
            }
            .frame(minHeight: 44)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .disabled(model.workflowList.isEmpty && model.pendingWorkflowName == nil)
        .accessibilityLabel("Workflow")
        .accessibilityValue(model.pendingWorkflowName.map { "Loading \($0)" } ?? (model.workflowName.isEmpty ? "None" : model.workflowName))
        .accessibilityHint("Choose another workflow")
        .sheet(isPresented: $open) {
            WorkflowPicker(model: model)
                .presentationDetents([.medium, .large])
                .presentationDragIndicator(.visible)
                .presentationBackground(Palette.ground)
        }
    }

    private var title: String {
        if let pending = model.pendingWorkflowName { return pending }
        return model.workflowName.isEmpty ? "Choose workflow" : model.workflowName
    }
}

/// Every workflow on the server in one searchable list, pinned ones first in their own order.
/// Each row shows the newest take made with it when one is in history, and the current one
/// names its model. Swipe or touch and hold to pin, unpin and order.
struct WorkflowPicker: View {
    @Bindable var model: StudioModel
    @Environment(\.dismiss) private var dismiss
    @State private var search = ""
    /// The newest image per workflow name, taken once when the chooser opens.
    @State private var newest: [String: ResultItem] = [:]

    var body: some View {
        NavigationStack {
            List {
                if let pending = model.pendingWorkflowName {
                    Section {
                        HStack(spacing: 10) {
                            ProgressView().controlSize(.small)
                            Text("Loading \(pending)")
                                .font(.studio(.subheadline))
                                .foregroundStyle(Palette.text2)
                                .lineLimit(2)
                            Spacer(minLength: 8)
                            Button("Stop") { model.cancelWorkflowSwitch() }
                                .font(.studio(.subheadline, strong: true))
                                .frame(minHeight: 44)
                        }
                    }
                }
                if !pinned.isEmpty {
                    Section {
                        ForEach(pinned, id: \.self) { row($0) }
                    } header: {
                        SectionLabel(text: "Pinned")
                    }
                }
                Section {
                    ForEach(others, id: \.self) { row($0) }
                    if pinned.isEmpty && others.isEmpty {
                        Text(model.workflowList.isEmpty ? "No workflows on the server" : "No workflow matches \"\(search)\"")
                            .font(.studio(.subheadline))
                            .foregroundStyle(Palette.text3)
                    }
                } header: {
                    if !pinned.isEmpty && !others.isEmpty {
                        SectionLabel(text: search.isEmpty ? "All workflows" : "Other matches")
                    }
                } footer: {
                    Text("A workflow brings its own graph and keeps your subject. To change only the model, use Model in Edit.")
                        .font(.studio(.footnote))
                        .foregroundStyle(Palette.text3)
                }
            }
            .listStyle(.insetGrouped)
            .scrollContentBackground(.hidden)
            .background(Palette.ground)
            .searchable(text: $search, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search workflows")
            .navigationTitle("Workflows")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .principal) {
                    Text("Workflows").font(.displayM).accessibilityAddTraits(.isHeader)
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
        .onAppear { newest = Self.newestTakes(model.results) }
    }

    private var matches: [String] {
        let text = search.trimmingCharacters(in: .whitespaces)
        let order = model.quickOrder
        guard !text.isEmpty else { return order }
        return order.filter { $0.localizedStandardContains(text) }
    }

    private var pinned: [String] { matches.filter { model.quickPins.contains($0) } }
    private var others: [String] { matches.filter { !model.quickPins.contains($0) } }

    static func newestTakes(_ results: [ResultItem]) -> [String: ResultItem] {
        var out: [String: ResultItem] = [:]
        for result in results where result.media == "image" && out[result.workflow] == nil {
            out[result.workflow] = result
        }
        return out
    }

    private func row(_ name: String) -> some View {
        let current = model.workflowName == name
        let loading = model.pendingWorkflowName == name
        let isPinned = model.quickPins.contains(name)
        return Button {
            model.switchWorkflow(to: name)
            dismiss()
        } label: {
            HStack(spacing: 12) {
                WorkflowThumb(model: model, take: newest[name])
                VStack(alignment: .leading, spacing: 2) {
                    Text(name)
                        .font(.studio(.body, strong: current))
                        .foregroundStyle(Palette.text1)
                        .lineLimit(2)
                        .truncationMode(.middle)
                    if let detail = detail(name, current: current) {
                        Text(detail)
                            .font(.studio(.footnote))
                            .foregroundStyle(Palette.text3)
                            .lineLimit(1)
                            .truncationMode(.middle)
                    }
                }
                Spacer(minLength: 8)
                if loading {
                    ProgressView().controlSize(.small)
                } else if current {
                    Image(systemName: "checkmark")
                        .font(.studio(.subheadline, strong: true))
                        .foregroundStyle(Palette.accentText)
                }
            }
            .frame(minHeight: 52)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .listRowBackground(current ? Palette.accentWash : Palette.raised)
        .swipeActions(edge: .trailing) {
            Button { model.toggleQuickPin(name) } label: {
                Label(isPinned ? "Unpin" : "Pin", systemImage: isPinned ? "pin.slash" : "pin")
            }
            .tint(Palette.accent)
        }
        .contextMenu {
            Button { model.toggleQuickPin(name) } label: {
                Label(isPinned ? "Unpin" : "Pin to the top", systemImage: isPinned ? "pin.slash" : "pin")
            }
            if isPinned {
                Button { model.moveQuickPin(name, by: -1) } label: { Label("Move up", systemImage: "arrow.up") }
                    .disabled(model.quickPins.first == name)
                Button { model.moveQuickPin(name, by: 1) } label: { Label("Move down", systemImage: "arrow.down") }
                    .disabled(model.quickPins.last == name)
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel(name)
        .accessibilityValue([current ? "Current" : nil, loading ? "Loading" : nil, isPinned ? "Pinned" : nil]
            .compactMap { $0 }.joined(separator: ", "))
        .accessibilityAddTraits(current ? [.isSelected] : [])
        .accessibilityActions {
            Button(isPinned ? "Unpin" : "Pin") { model.toggleQuickPin(name) }
            if isPinned {
                Button("Move up") { model.moveQuickPin(name, by: -1) }
                Button("Move down") { model.moveQuickPin(name, by: 1) }
            }
        }
    }

    /// Facts only: the current workflow's model file, else when its newest take was made.
    private func detail(_ name: String, current: Bool) -> String? {
        if current, let file = ControlGrouping.primaryModelControls(model.controls).first?.value.stringValue {
            return LoraCard.displayName(file)
        }
        guard let take = newest[name], take.created.timeIntervalSince1970 > 946_684_800 else { return nil }
        return "Last take \(take.created.formatted(.relative(presentation: .named)))"
    }
}

/// A small square of the newest take made with a workflow, or a quiet placeholder.
private struct WorkflowThumb: View {
    @Bindable var model: StudioModel
    let take: ResultItem?
    @State private var image: UIImage?

    var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 8, style: .continuous).fill(Palette.fill2)
            if let image {
                Image(uiImage: image).resizable().aspectRatio(contentMode: .fill)
            } else {
                Image(systemName: "square.stack.3d.up")
                    .font(.studio(.footnote))
                    .foregroundStyle(Palette.text3)
            }
        }
        .frame(width: 44, height: 44)
        .clipShape(.rect(cornerRadius: 8, style: .continuous))
        .accessibilityHidden(true)
        .task(id: take?.id) {
            guard let take else { image = nil; return }
            image = await model.thumbnail(for: take, maxPixel: 120)
        }
    }
}
