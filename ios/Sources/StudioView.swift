import SwiftUI

// MARK: - Studio (design spec section 4.3, desktop `studio_view.rs`)

struct StudioView: View {
    @Bindable var model: StudioModel
    @Namespace private var zoom
    @State private var viewerResultId: String?
    @State private var editOpen = false
    @State private var editFraction: CGFloat = 0.55
    @State private var keyboardVisible = false
    @State private var showsHistory = false
    /// The space Studio has, ignoring the keyboard, so typing never flips the layout.
    @State private var size: CGSize = .zero

    var body: some View {
        NavigationStack {
            // A fixed header over both columns instead of the system bar: no scroll view
            // drives it, so scrolling either column never blurs it over the other column or
            // hides it and shifts the stage (the unfolded scroll bugs).
            VStack(spacing: 0) {
                CreateHeader(model: model, showsHistory: (editOpen && isStacked) ? nil : $showsHistory)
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
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background {
                    Color.clear
                        .onGeometryChange(for: CGSize.self) { $0.size } action: { size = $0 }
                        .ignoresSafeArea(.keyboard)
                }
            }
            .background(Palette.ground)
            .toolbar(.hidden, for: .navigationBar)
            .navigationDestination(item: $viewerResultId) { id in
                ViewerView(model: model, resultId: id, zoom: zoom)
            }
            .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillShowNotification)) { note in
                withAnimation(Motion.snappy) { keyboardVisible = keyboardIsOnScreen(note) }
            }
            .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardDidShowNotification)) { note in
                withAnimation(Motion.snappy) { keyboardVisible = keyboardIsOnScreen(note) }
            }
            .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) { _ in
                withAnimation(Motion.snappy) { keyboardVisible = false }
            }
            .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardDidHideNotification)) { _ in
                withAnimation(Motion.snappy) { keyboardVisible = false }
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

    private var isStacked: Bool { StudioLayout(size: size) == .stacked }

    // MARK: Narrow: one column (iPhone, iPhone Duo folded)

    /// The take fills the space above the recent strip and the composer, in thumb reach.
    /// With Edit open the picture refits above the panel in the remaining height, whole
    /// and interactive, with its progress; the panel is in layout, never over the picture.
    private var stacked: some View {
        GeometryReader { proxy in
            if editOpen {
                let remaining = proxy.size.height
                let topHeight = (keyboardVisible || editFraction >= 0.85) ? 0 : remaining * (1 - editFraction)
                VStack(spacing: 0) {
                    if topHeight > 0 {
                        compactHero(width: proxy.size.width, height: topHeight)
                    }
                    EditPanelContent(
                        model: model, fraction: $editFraction, keyboardVisible: $keyboardVisible,
                        containerHeight: remaining
                    ) { editOpen = false }
                    .frame(height: remaining - topHeight)
                }
                .animation(Motion.snappy, value: editFraction)
                .animation(Motion.snappy, value: keyboardVisible)
            } else {
                VStack(spacing: 0) {
                    stage(narrow: true)
                    Composer(model: model, onTune: {
                        editFraction = 0.55
                        editOpen = true
                    })
                    .padding(.horizontal, 10)
                    .padding(.bottom, 8)
                    .padding(.top, 2)
                }
            }
        }
        .transition(.opacity)
    }

    /// The whole picture fitted into what the panel leaves above it.
    private func compactHero(width: CGFloat, height: CGFloat) -> some View {
        let space = CGSize(width: max(width - 24, 100), height: max(height - 14, 80))
        let fitted = CreateStage.heroSize(aspect: heroAspect, in: space)
        return HeroTile(model: model, zoom: zoom, newestId: nil, onOpen: openViewer)
            .frame(width: min(fitted.width, space.width), height: min(fitted.height, space.height))
            .frame(maxWidth: .infinity)
            .padding(.top, 2)
            .padding(.bottom, 12)
            .frame(height: height, alignment: .top)
    }

    /// Width over height of the newest or live picture, else the workflow's own size.
    private var heroAspect: CGFloat {
        if let image = model.latestImage, image.size.height > 0 { return image.size.width / image.size.height }
        if let size = model.targetSize { return size.width / size.height }
        return 1
    }

    // MARK: Wide: two panes (iPhone Duo unfolded, iPad, iPhone landscape)

    private func splitPanes(controlsWidth: CGFloat) -> some View {
        // Picture pane leading, Edit pane trailing (brief 9.3). Each scrolls (or not) on
        // its own under the fixed header. Size ignores the keyboard, so typing never flips
        // this layout; the picture pane keeps its live line.
        HStack(spacing: 0) {
            // The picture pane ignores the keyboard, so typing in the Edit pane never
            // resizes or moves the take.
            stage(narrow: false)
                .ignoresSafeArea(.keyboard, edges: .bottom)
            EditPane(model: model)
                .frame(width: controlsWidth)
        }
        .transition(.opacity)
    }

    private func stage(narrow: Bool) -> some View {
        StageView(
            model: model, zoom: zoom, narrow: narrow,
            showsHistory: $showsHistory,
            onOpenNewest: openViewer,
            onOpen: { viewerResultId = $0 },
            onOpenGallery: { model.selectedTab = 1 }
        )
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
}

// MARK: - Header

/// The Create page's own header, fixed above both columns: the one workflow chooser over what
/// Create is doing, then the edited indicator, history and the server connection.
struct CreateHeader: View {
    @Bindable var model: StudioModel
    /// Nil hides History, for layouts where the stage (and its history sheet) is not shown.
    var showsHistory: Binding<Bool>?

    var body: some View {
        HStack(alignment: .center, spacing: 4) {
            VStack(alignment: .leading, spacing: 0) {
                WorkflowChooserButton(model: model)
                StageHeader(model: model, imageCount: 0, compact: true)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            DraftStatusChip(model: model)
            if let showsHistory, model.results.contains(where: { $0.media == "image" }) {
                Button { showsHistory.wrappedValue = true } label: {
                    Image(systemName: "clock.arrow.circlepath")
                        .font(.system(size: 16, weight: .medium))
                        .foregroundStyle(Palette.text2)
                        .frame(width: 44, height: 44)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("History")
                .accessibilityHint("Recent takes, to show one large, compare or reuse")
            }
            ConnectionButton(model: model)
        }
        .padding(.leading, 16)
        .padding(.trailing, 6)
        .padding(.top, 2)
        .padding(.bottom, 4)
        .background(Palette.chrome)
        .overlay(alignment: .bottom) { Divider() }
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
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
