import SwiftUI

// MARK: - Studio (design spec section 4.3, desktop `studio_view.rs`)

struct StudioView: View {
    @Bindable var model: StudioModel
    @Namespace private var zoom
    @State private var viewerResultId: String?
    @State private var tuneOpen = false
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
            .sheet(isPresented: $tuneOpen) {
                TuneSheet(model: model)
            }
            // One tap when your run or batch is done, none per image in Auto; a buzz if it fails.
            .sensoryFeedback(.success, trigger: model.finishedRuns) { _, _ in
                !model.auto && model.queue.queuePending.isEmpty
            }
            .sensoryFeedback(.error, trigger: model.failedRuns)
            .onChange(of: StudioLayout(size: size)) { _, layout in
                // Unfolding shows Tune beside the stage, so the sheet has nothing left to do.
                if case .split = layout { tuneOpen = false }
            }
        }
    }

    // MARK: Narrow: one column (iPhone, iPhone Duo folded)

    /// The stage fills the screen and the composer floats at the bottom, in thumb reach.
    private var stacked: some View {
        StageView(model: model, zoom: zoom, narrow: true, onOpenNewest: openViewer, onOpen: { viewerResultId = $0 })
            .safeAreaInset(edge: .bottom, spacing: 0) {
                Composer(model: model, onTune: { tuneOpen = true })
                    .padding(.horizontal, 10)
                    .padding(.bottom, 8)
                    .padding(.top, 4)
                    .background { ComposerFade() }
            }
            .transition(.opacity)
    }

    // MARK: Wide: two panes (iPhone Duo unfolded, iPad, iPhone landscape)

    private func splitPanes(controlsWidth: CGFloat) -> some View {
        HStack(spacing: 0) {
            TunePane(model: model)
                .frame(width: controlsWidth)
            StageView(model: model, zoom: zoom, narrow: false, onOpenNewest: openViewer, onOpen: { viewerResultId = $0 })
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

// MARK: - Tune sheet (narrow)

/// Avoid, Model and Sampling as a sheet over the stage. Half height first, so the image and the
/// composer stay in view while you change a setting.
struct TuneSheet: View {
    @Bindable var model: StudioModel
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            ScrollView {
                TuneSections(model: model)
                    .padding(.top, 4)
                    .padding(.bottom, 24)
            }
            .scrollDismissesKeyboard(.interactively)
            .background(Palette.ground)
            .navigationTitle("Tune")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
        .environment(model)
        .presentationDetents([.medium, .large])
        .presentationBackground(Palette.ground)
        .presentationDragIndicator(.visible)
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
            }
            .accessibilityLabel("Server connection")
            .accessibilityValue("Connected to \(model.serverName)")
        } else {
            Button {
                Task { await model.connect() }
            } label: {
                if model.connection == .connecting {
                    Image(systemName: "arrow.triangle.2.circlepath")
                        .foregroundStyle(Palette.warn)
                } else {
                    Image(systemName: "wifi.slash").foregroundStyle(Palette.fault)
                }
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
