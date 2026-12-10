import SwiftUI

// MARK: - Studio (design spec section 4.3, desktop `studio_view.rs`)

struct StudioView: View {
    @Bindable var model: StudioModel
    @Namespace private var zoom
    @State private var viewerResultId: String?
    @State private var editOpen = false
    /// The space Studio has, ignoring the keyboard, so typing never flips the layout.
    @State private var size: CGSize = .zero

    var body: some View {
        NavigationStack {
            Group {
                if size == .zero {
                    // Nothing until the first measurement, so an unfolded iPhone Duo never
                    // flashes the one-column layout before the two panes.
                    Color.clear
                } else {
                    switch StudioLayout(size: size) {
                    case .stacked: stacked
                    case .split(let controlsWidth): splitPanes(controlsWidth: controlsWidth)
                    }
                }
            }
            .background {
                Color.clear
                    .onGeometryChange(for: CGSize.self) { $0.size } action: { size = $0 }
                    .ignoresSafeArea(.keyboard)
            }
            .background(Palette.ground)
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
            .navigationDestination(item: $viewerResultId) { id in
                ViewerView(model: model, resultId: id, zoom: zoom)
            }
            .sheet(isPresented: $editOpen) {
                EditSheet(model: model)
            }
            // One tap when your run or batch is done, none per image in Auto; a buzz if it fails.
            .sensoryFeedback(.success, trigger: model.finishedRuns) { _, _ in
                !model.auto && model.queue.queuePending.isEmpty
            }
            .sensoryFeedback(.error, trigger: model.failedRuns)
            .onChange(of: StudioLayout(size: size)) { _, layout in
                // Unfolding shows Edit beside the stage, so the sheet has nothing left to do.
                if case .split = layout { editOpen = false }
            }
        }
    }

    // MARK: Narrow: one column (iPhone, iPhone Duo folded)

    /// The stage fills the screen and the composer floats at the bottom, in thumb reach.
    private var stacked: some View {
        StageView(model: model, zoom: zoom, narrow: true, onOpenNewest: openViewer, onOpen: { viewerResultId = $0 })
            .safeAreaInset(edge: .bottom, spacing: 0) {
                Composer(model: model, onTune: { editOpen = true })
                    .padding(.horizontal, 10)
                    .padding(.bottom, 8)
                    .padding(.top, 4)
                    .background { ComposerFade() }
            }
            .transition(.opacity)
    }

    // MARK: Wide: two panes (iPhone Duo unfolded, iPad, iPhone landscape)

    private func splitPanes(controlsWidth: CGFloat) -> some View {
        // Picture pane leading, Edit pane trailing (brief 9.3). Size ignores the keyboard,
        // so typing never flips this layout; the picture pane keeps its live line.
        HStack(spacing: 0) {
            StageView(model: model, zoom: zoom, narrow: false, onOpenNewest: openViewer, onOpen: { viewerResultId = $0 })
            EditPane(model: model)
                .frame(width: controlsWidth)
        }
        .transition(.opacity)
    }

    /// Opens the viewer on the live run while one develops (its first page, before any
    /// finished image), and on the newest result otherwise, including when that picture
    /// is still loading, offline, missing or failed. No take and no run: nothing to open.
    private func openViewer() {
        if model.isRunning {
            viewerResultId = StudioModel.livePageId
            return
        }
        guard let id = model.results.first(where: { $0.media == "image" })?.id else { return }
        viewerResultId = id
    }

    private var workflowMenu: some View {
        Menu {
            ForEach(model.workflowList, id: \.self) { name in
                Button {
                    Task { await model.loadWorkflow(name: name) }
                } label: {
                    if model.workflow?.serverFile == "workflows/\(name).json" {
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
                    .foregroundStyle(Palette.text1)
                    .lineLimit(1)
                Image(systemName: "chevron.down")
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(Palette.text3)
            }
        }
        .accessibilityLabel("Workflow")
        .accessibilityValue(model.workflowName)
    }
}

// MARK: - Edit sheet (narrow)

/// Run row, Prompt, Avoid, Workflow, Model and sampling as a sheet over the stage.
/// At the 0.55 detent the hero stays visible above the sheet, shrunk to the remaining
/// height, with its step pill and live line: edit while monitoring (brief 9.1). At the
/// large detent, or with the keyboard up, a 64 pt monitoring strip takes its place under
/// the grabber. Generate, Auto and Stop ride in a bottom safe-area inset above the
/// keyboard; tag suggestions sit in the prompt editors' accessory strip above that.
struct EditSheet: View {
    @Bindable var model: StudioModel
    @Environment(\.dismiss) private var dismiss
    @State private var detent: PresentationDetent = .fraction(0.55)
    @State private var keyboardVisible = false

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                if showsMonitoringStrip {
                    MonitoringStrip(model: model) {
                        withAnimation { detent = .fraction(0.55) }
                    }
                    .transition(.opacity)
                }
                ScrollView {
                    EditSections(model: model)
                        .padding(.top, 8)
                        .padding(.bottom, 24)
                }
                .scrollIndicators(.hidden)
                .scrollDismissesKeyboard(.interactively)
                .background(Palette.ground)
            }
            .safeAreaInset(edge: .bottom, spacing: 0) {
                EditActionBar(model: model, dismissesKeyboardOnGenerate: true)
            }
            .navigationTitle("Edit")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
        .environment(model)
        .presentationDetents([.fraction(0.55), .large], selection: $detent)
        .presentationBackground(Palette.ground)
        .presentationDragIndicator(.visible)
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillShowNotification)) { _ in
            keyboardVisible = true
        }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) { _ in
            keyboardVisible = false
        }
    }

    private var showsMonitoringStrip: Bool {
        (detent == .large || keyboardVisible)
            && (model.isRunning || model.latestImage != nil
                || model.results.contains { $0.media == "image" })
    }
}

// MARK: - Connection button (nav bar trailing)

/// Connected: a menu that names the server and offers Reconnect, so a stray tap never reloads
/// the studio. Offline or connecting: one tap tries again.
struct ConnectionButton: View {
    @Bindable var model: StudioModel

    var body: some View {
        if model.connection == .connected {
            Menu {
                Section(menuTitle) {
                    Button {
                        Task { await model.connect() }
                    } label: {
                        Label("Reconnect", systemImage: "arrow.clockwise")
                    }
                }
            } label: {
                Image(systemName: "circle.fill").font(.system(size: 10)).foregroundStyle(Palette.ok)
                    .frame(width: 44, height: 44)
                    .contentShape(.rect)
            }
            .accessibilityLabel("Server connection")
            .accessibilityValue("Connected to \(model.serverName)")
        } else {
            Button {
                Task { await model.connect() }
            } label: {
                Group {
                    if model.connection == .connecting {
                        Image(systemName: "arrow.triangle.2.circlepath")
                            .foregroundStyle(Palette.warn)
                    } else {
                        Image(systemName: "wifi.slash").foregroundStyle(Palette.fault)
                    }
                }
                .frame(width: 44, height: 44)
                .contentShape(.rect)
            }
            .accessibilityLabel("Server connection")
            .accessibilityValue(model.connection.rawValue)
            .accessibilityHint("Tries to connect again")
        }
    }

    private var menuTitle: String {
        if let version = model.stats?.system?.comfyuiVersion, !version.isEmpty {
            return "\(model.serverName), ComfyUI \(version)"
        }
        return model.serverName
    }
}
