import SwiftUI

// MARK: - Studio (design spec section 4.3)

struct StudioView: View {
    @Bindable var model: StudioModel
    @Environment(\.dynamicTypeSize) private var typeSize
    @Namespace private var zoom
    #if DEBUG
    @State private var tab = ["prompt": 0, "model": 1, "sampling": 2][
        ProcessInfo.processInfo.environment["SIM_COMFY_STUDIO_TAB"]?.lowercased() ?? ""
    ] ?? 0
    #else
    @State private var tab = 0
    #endif
    @State private var viewerResultId: String?
    /// The space Studio has, ignoring the keyboard, so typing never flips the layout.
    @State private var size: CGSize = .zero

    var body: some View {
        NavigationStack {
            Group {
                switch StudioLayout(size: size) {
                case .stacked: stacked
                case .split(let controlsWidth): splitPanes(controlsWidth: controlsWidth)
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
        }
    }

    // MARK: Narrow: one column (iPhone, iPhone Duo folded)

    private var stacked: some View {
        ScrollView {
            VStack(spacing: 0) {
                Well(model: model, zoom: zoom, onOpen: openViewer)
                    .frame(height: wellHeight)
                    .padding(.horizontal, 16)
                StatusLine(model: model)
                    .padding(.horizontal, 16)
                // The tab picker pins under the nav bar so the well can scroll away and give the
                // controls the whole screen.
                LazyVStack(spacing: 0, pinnedViews: .sectionHeaders) {
                    Section {
                        ControlsArea(model: model, tab: $tab)
                    } header: {
                        Picker("Controls", selection: $tab) {
                            Text("Prompt").tag(0)
                            Text("Model").tag(1)
                            Text("Sampling").tag(2)
                        }
                        .pickerStyle(.segmented)
                        .padding(.horizontal, 16)
                        .padding(.vertical, 12)
                        .background(Palette.ground)
                    }
                }
            }
        }
        .scrollDismissesKeyboard(.interactively)
        .safeAreaInset(edge: .bottom) {
            Dock(model: model)
                .padding(.horizontal, 16)
                .padding(.bottom, 8)
        }
        .transition(.opacity)
    }

    // MARK: Wide: two panes (iPhone Duo unfolded, iPad, iPhone landscape)

    private func splitPanes(controlsWidth: CGFloat) -> some View {
        HStack(spacing: 0) {
            ControlsPane(model: model)
                .frame(width: controlsWidth)
            Rectangle()
                .fill(Palette.separator)
                .frame(width: 0.5)
                .ignoresSafeArea(edges: .bottom)
            StagePane(model: model, zoom: zoom, onOpenWell: openViewer, onOpenResult: { viewerResultId = $0 })
        }
        .transition(.opacity)
    }

    /// Opens the newest finished image. During a run (Auto included) the well shows a live
    /// preview that is not a result yet, so the viewer opens on the newest result and then
    /// follows each new one as it lands.
    private func openViewer() {
        guard let id = model.results.first(where: { $0.media == "image" })?.id else { return }
        viewerResultId = id
    }

    /// 40 percent of the height Studio has, between 220 and 400 (design spec 4.3.1).
    private var wellHeight: CGFloat {
        if typeSize.isAccessibilitySize { return 180 }
        guard size.height > 0 else { return 300 }
        return min(max(size.height * 0.4, 220), 400)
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
                    .foregroundStyle(Palette.text3)
            }
        }
    }
}

// MARK: - Well (design spec sections 4.3.1, 5)

struct Well: View {
    @Bindable var model: StudioModel
    var zoom: Namespace.ID
    var onOpen: () -> Void

    var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 24, style: .continuous)
                .fill(Palette.well)
            if let image = model.latestImage {
                if let id = newestImageId {
                    wellImage(image).matchedTransitionSource(id: id, in: zoom)
                } else {
                    wellImage(image)
                }
            } else if model.runState == .running {
                VStack(spacing: 8) {
                    Image(systemName: "sparkle")
                        .font(.system(size: 28))
                        .foregroundStyle(Palette.accentSoft)
                        .symbolEffect(.breathe)
                    Text(model.progressNodeTitle ?? "Waiting for the first preview")
                        .font(.footnote)
                        .foregroundStyle(Palette.onWellDim)
                }
            } else {
                placeholder
            }
            if model.isRunning {
                VStack {
                    Spacer()
                    ProgressView(value: model.progress)
                        .progressViewStyle(.linear)
                        .tint(Palette.accentSoft)
                        .padding(.horizontal, 16)
                        .padding(.bottom, 12)
                }
            }
        }
        .frame(maxHeight: .infinity)
        .contentShape(.rect)
        .onTapGesture { onOpen() }
    }

    private func wellImage(_ image: UIImage) -> some View {
        Image(uiImage: image)
            .resizable()
            .aspectRatio(contentMode: .fit)
            .clipShape(.rect(cornerRadius: 8, style: .continuous))
            .padding(16)
            .animation(Motion.easeOut, value: image)
    }

    /// The dashed frame waiting for the first image, at the size the workflow will produce.
    private var placeholder: some View {
        RoundedRectangle(cornerRadius: 8, style: .continuous)
            .strokeBorder(style: StrokeStyle(lineWidth: 1.5, dash: [6, 4]))
            .foregroundStyle(.white.opacity(0.18))
            .aspectRatio(targetSize.map { $0.width / $0.height }, contentMode: .fit)
            .overlay {
                VStack(spacing: 6) {
                    Text("Your next image appears here")
                        .font(.displayM)
                        .foregroundStyle(Palette.onWell)
                    if let targetSize {
                        Text(verbatim: "\(Int(targetSize.width)) × \(Int(targetSize.height))")
                            .font(.footnote.monospacedDigit())
                            .foregroundStyle(Palette.onWellDim)
                    }
                }
                .padding(10)
            }
            .padding(16)
    }

    /// The newest finished image, which is the one the viewer opens on.
    private var newestImageId: String? {
        model.results.first { $0.media == "image" }?.id
    }

    /// The workflow's own width and height inputs, so the frame matches the image to come.
    private var targetSize: (width: Double, height: Double)? {
        guard let width = model.controls.first(where: { $0.key == "width" })?.value.numberValue,
              let height = model.controls.first(where: { $0.key == "height" })?.value.numberValue,
              width > 0, height > 0 else { return nil }
        return (width, height)
    }
}

// MARK: - Status line (design spec 4.3.1)

struct StatusLine: View {
    @Bindable var model: StudioModel

    var body: some View {
        HStack(spacing: 6) {
            switch model.runState {
            case .idle:
                Text("Ready").font(.footnote).foregroundStyle(Palette.text3)
            case .queued:
                Image(systemName: "clock").font(.caption).foregroundStyle(Palette.text3)
                Text("Queued").font(.footnote).foregroundStyle(Palette.text3)
            case .running:
                Image(systemName: "sparkle").font(.caption).foregroundStyle(Palette.accentSoft)
                Text("Developing \(Int(model.progressValue)) / \(Int(model.progressMax))")
                    .font(.footnote.monospacedDigit())
                    .foregroundStyle(Palette.text2)
                    .monospacedDigit()
            case .done:
                Image(systemName: "checkmark.circle.fill").font(.caption).foregroundStyle(Palette.ok)
                Text("Done").font(.footnote).foregroundStyle(Palette.text2)
            case .failed:
                Image(systemName: "exclamationmark.triangle.fill").font(.caption).foregroundStyle(Palette.fault)
                Text(model.errorText ?? "Run failed").font(.footnote).foregroundStyle(Palette.fault)
                    .lineLimit(3)
            case .stopped:
                Text("Stopped").font(.footnote).foregroundStyle(Palette.text3)
            }
            Spacer()
            if model.connection != .connected {
                Image(systemName: model.connection == .connecting ? "arrow.triangle.2.circlepath" : "wifi.slash")
                    .font(.caption)
                    .foregroundStyle(model.connection == .connecting ? Palette.warn : Palette.fault)
                Text("Not connected").font(.footnote).foregroundStyle(Palette.text3)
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
