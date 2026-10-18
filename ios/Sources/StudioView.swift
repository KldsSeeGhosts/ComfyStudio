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
