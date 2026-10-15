import SwiftUI

// MARK: - History (design spec section 4.4)

struct HistoryView: View {
    @Bindable var model: StudioModel
    @State private var searchText = ""

    private var filtered: [ResultItem] {
        searchText.isEmpty ? model.results : model.results.filter {
            $0.title.localizedCaseInsensitiveContains(searchText) || $0.workflow.localizedCaseInsensitiveContains(searchText)
        }
    }

    var body: some View {
        NavigationStack {
            Group {
                if model.results.isEmpty {
                    ContentUnavailableView {
                        Text("Nothing here yet").font(.displayM)
                    } description: {
                        Text("Images you generate appear here.")
                    } actions: {
                        Button("Go to Studio") {}
                            .buttonStyle(.bordered)
                            .tint(Palette.clayText)
                    }
                } else {
                    List {
                        if !model.queue.queueRunning.isEmpty || !model.queue.queuePending.isEmpty {
                            Section("Queue") {
                                ForEach(queueItems, id: \.0) { item in
                                    QueueRow(model: model, promptId: item.1, position: item.2, running: item.3)
                                }
                            }
                        }
                        Section("This session") {
                            ForEach(filtered) { result in
                                NavigationLink(value: result.id) {
                                    HistoryRow(result: result)
                                }
                            }
                        }
                    }
                }
            }
            .navigationTitle("History")
            .navigationBarTitleDisplayMode(.large)
            .searchable(text: $searchText, prompt: "Search prompts")
            .refreshable { await model.refresh() }
            .navigationDestination(for: String.self) { id in
                ViewerView(model: model, resultId: id)
            }
        }
    }

    private var queueItems: [(Double, String, Int, Bool)] {
        var items: [(Double, String, Int, Bool)] = []
        for (index, run) in model.queue.queueRunning.enumerated() {
            items.append((run.number, run.promptId, index + 1, true))
        }
        for (index, run) in model.queue.queuePending.enumerated() {
            items.append((run.number, run.promptId, index + 1, false))
        }
        return items
    }
}

struct QueueRow: View {
    @Bindable var model: StudioModel
    let promptId: String
    let position: Int
    let running: Bool

    var body: some View {
        HStack(spacing: 12) {
            ZStack {
                Circle().fill(Palette.linen).frame(width: 40, height: 40)
                Text("\(position)")
                    .font(.numeric)
                    .foregroundStyle(Palette.ink2)
            }
            VStack(alignment: .leading, spacing: 2) {
                Text(running ? "Running" : "Waiting").font(.subheadline)
                Text(running ? "Step \(Int(model.progressValue)) of \(Int(model.progressMax))" : "In the queue")
                    .font(.footnote)
                    .foregroundStyle(Palette.ink3)
            }
            Spacer()
            Button {
                Task { await model.stop() }
            } label: {
                Image(systemName: "xmark.circle.fill")
                    .foregroundStyle(Palette.inkOff)
                    .frame(minWidth: 44, minHeight: 44)
            }
        }
        .listRowBackground(running ? Palette.clayWash : Palette.vellum)
    }
}

struct HistoryRow: View {
    let result: ResultItem
    @State private var image: UIImage?

    var body: some View {
        HStack(spacing: 12) {
            Group {
                if let image {
                    Image(uiImage: image).resizable().aspectRatio(contentMode: .fill)
                } else {
                    Palette.linen
                }
            }
            .frame(width: 72, height: 72)
            .clipShape(.rect(cornerRadius: 14, style: .continuous))
            VStack(alignment: .leading, spacing: 4) {
                Text(result.title)
                    .font(.subheadline)
                    .lineLimit(2)
                    .foregroundStyle(Palette.ink)
                Text("\(result.workflow), \(result.media)")
                    .font(.footnote)
                    .foregroundStyle(Palette.ink3)
            }
        }
        .padding(.vertical, 4)
        .task {
            // Thumbnails load lazily; the native app decodes downscaled to keep memory flat.
            image = ResultImageCache.shared.thumbnail(for: result)
        }
    }
}

// MARK: - Viewer (design spec section 4.5)

struct ViewerView: View {
    @Bindable var model: StudioModel
    var resultId: String?

    var body: some View {
        Group {
            if let image = model.latestImage {
                ScrollView([.horizontal, .vertical]) {
                    Image(uiImage: image)
                        .resizable()
                        .aspectRatio(contentMode: .fit)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
                .background(.black)
            } else {
                ContentUnavailableView("No image yet", systemImage: "photo")
                    .background(.black)
            }
        }
        .toolbarBackground(.hidden, for: .navigationBar)
        .toolbarColorScheme(.dark, for: .navigationBar)
        .navigationTitle("Preview")
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// In-memory thumbnails so the history list does not decode full images.
final class ResultImageCache: @unchecked Sendable {
    static let shared = ResultImageCache()
    private var cache: [String: UIImage] = [:]
    private let lock = NSLock()

    func thumbnail(for result: ResultItem) -> UIImage? {
        lock.lock()
        if let cached = cache[result.id] { lock.unlock(); return cached }
        lock.unlock()
        return nil
    }

    func store(_ image: UIImage, for result: ResultItem) {
        lock.lock()
        cache[result.id] = image
        lock.unlock()
    }
}

// MARK: - Settings (design spec section 4.6)

struct SettingsView: View {
    @Bindable var model: StudioModel

    var body: some View {
        NavigationStack {
            Form {
                Section("Server") {
                    Button {
                        Task { await model.connect() }
                    } label: {
                        HStack {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(model.serverName).font(.body).foregroundStyle(Palette.ink)
                                Text(model.serverURL)
                                    .font(.footnote.monospaced())
                                    .foregroundStyle(Palette.ink3)
                            }
                            Spacer()
                            switch model.connection {
                            case .connected: Image(systemName: "checkmark.circle.fill").foregroundStyle(Palette.ok)
                            case .connecting: ProgressView()
                            case .offline: Image(systemName: "wifi.slash").foregroundStyle(Palette.fault)
                            }
                        }
                    }
                    if let stats = model.stats {
                        HStack {
                            Text("ComfyUI").foregroundStyle(Palette.ink)
                            Spacer()
                            Text(stats.system?.comfyuiVersion ?? "")
                                .font(.numeric)
                                .foregroundStyle(Palette.ink2)
                        }
                        HStack {
                            Text("Server file helper").foregroundStyle(Palette.ink)
                            Spacer()
                            if model.helperInstalled {
                                Label("Installed", systemImage: "checkmark.seal.fill")
                                    .font(.footnote)
                                    .foregroundStyle(Palette.ok)
                            } else {
                                Label("Not installed", systemImage: "minus.circle")
                                    .font(.footnote)
                                    .foregroundStyle(Palette.ink3)
                            }
                        }
                    }
                }
                Section("Generation") {
                    Picker("Live preview", selection: Binding(
                        get: { model.settings.previewMethod },
                        set: { model.settings.previewMethod = $0 }
                    )) {
                        Text("Automatic").tag(PreviewMethod.auto)
                        Text("Fast color").tag(PreviewMethod.latent2rgb)
                        Text("Sharp (TAESD)").tag(PreviewMethod.taesd)
                        Text("Off").tag(PreviewMethod.none)
                    }
                    Picker("Image outputs", selection: Binding(
                        get: { model.settings.outputMode },
                        set: { model.settings.outputMode = $0 }
                    )) {
                        Text("Follow the workflow").tag(OutputMode.workflow)
                        Text("Always save").tag(OutputMode.save)
                        Text("Preview only").tag(OutputMode.preview)
                    }
                    Toggle("Live preview while running", isOn: Binding(
                        get: { model.settings.livePreview },
                        set: { model.settings.livePreview = $0 }
                    ))
                }
                Section("Prompt") {
                    Toggle("Tag suggestions", isOn: Binding(
                        get: { model.settings.tagSuggestions },
                        set: { model.settings.tagSuggestions = $0 }
                    ))
                    Picker("Insert tags with", selection: Binding(
                        get: { model.settings.tagStyle },
                        set: { model.settings.tagStyle = $0 }
                    )) {
                        Text("Spaces").tag(TagStyle.spaces)
                        Text("Underscores").tag(TagStyle.underscores)
                    }
                    .pickerStyle(.segmented)
                }
            }
            .navigationTitle("Settings")
            .navigationBarTitleDisplayMode(.large)
        }
    }
}
