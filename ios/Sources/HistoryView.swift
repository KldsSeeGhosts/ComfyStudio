import SwiftUI

// MARK: - History (design spec section 4.4)

struct HistoryView: View {
    @Bindable var model: StudioModel
    @Namespace private var zoom
    @State private var searchText = ""
    @State private var deleting: ResultItem?

    private var filtered: [ResultItem] {
        searchText.isEmpty ? model.results : model.results.filter {
            $0.title.localizedCaseInsensitiveContains(searchText) || $0.workflow.localizedCaseInsensitiveContains(searchText)
        }
    }

    var body: some View {
        NavigationStack {
            Group {
                if model.results.isEmpty && queueItems.isEmpty {
                    emptyState
                } else if filtered.isEmpty && queueItems.isEmpty {
                    ContentUnavailableView.search
                } else {
                    list
                }
            }
            .background(Palette.ground)
            .navigationTitle("History")
            .navigationBarTitleDisplayMode(.large)
            .searchable(text: $searchText, prompt: "Search prompts")
            .refreshable {
                if model.connection == .offline { await model.connect() } else { await model.refreshNow() }
            }
            .navigationDestination(for: String.self) { id in
                ViewerView(model: model, resultId: id, zoom: zoom)
            }
            .confirmDelete(isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } })) {
                if let result = deleting { try? await model.delete(result) }
            }
        }
    }

    @ViewBuilder
    private var emptyState: some View {
        if model.connection == .offline {
            ContentUnavailableView {
                Text("Not connected").font(.displayM)
            } description: {
                Text("History comes from \(model.serverName). Connect to see it.").foregroundStyle(Palette.text2)
            } actions: {
                Button("Retry") { Task { await model.connect() } }
                    .buttonStyle(.bordered)
                    .tint(Palette.text1)
            }
        } else if model.connection == .connecting {
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            nothingYet
        }
    }

    private var nothingYet: some View {
        ContentUnavailableView {
            Text("Nothing here yet").font(.displayM)
        } description: {
            Text("Images you generate appear here.").foregroundStyle(Palette.text2)
        } actions: {
            Button("Go to Studio") { model.selectedTab = 0 }
                .buttonStyle(.bordered)
                .tint(Palette.text1)
        }
    }

    private var list: some View {
        List {
            if !model.queue.queueRunning.isEmpty || !model.queue.queuePending.isEmpty {
                Section("Queue") {
                    ForEach(queueItems, id: \.promptId) { item in
                        QueueRow(model: model, promptId: item.promptId, position: item.position, running: item.running)
                            .swipeActions(edge: .trailing) {
                                Button("Cancel", systemImage: "xmark", role: .destructive) {
                                    Task { await model.cancel(promptId: item.promptId) }
                                }
                            }
                    }
                }
            }
            if !filtered.isEmpty {
                Section {
                    ForEach(filtered) { result in
                        Group {
                            if result.media == "image" {
                                NavigationLink(value: result.id) { row(result) }
                            } else {
                                row(result)
                            }
                        }
                        .listRowBackground(Palette.raised)
                        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                            if model.canDelete(result) {
                                Button("Delete", systemImage: "trash", role: .destructive) {
                                    deleting = result
                                }
                            }
                        }
                    }
                } header: {
                    SectionLabel(text: "Results", count: "\(filtered.count)")
                }
            }
        }
        .scrollContentBackground(.hidden)
    }

    private func row(_ result: ResultItem) -> some View {
        HistoryRow(model: model, result: result, zoom: zoom) { deleting = result }
    }

    private var queueItems: [(number: Double, promptId: String, position: Int, running: Bool)] {
        var items: [(number: Double, promptId: String, position: Int, running: Bool)] = []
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
            if running {
                ring
            } else {
                ZStack {
                    Circle().fill(Palette.fill2).frame(width: 40, height: 40)
                    Text("\(position)")
                        .font(.numeric)
                        .foregroundStyle(Palette.accentText)
                }
            }
            VStack(alignment: .leading, spacing: 2) {
                Text(running ? "Running" : "Waiting").font(.subheadline)
                Text(running ? "Step \(Int(model.progressValue)) of \(Int(model.progressMax))" : "In the queue")
                    .font(.footnote)
                    .foregroundStyle(Palette.text3)
            }
            Spacer()
            Button {
                Task { await model.cancel(promptId: promptId) }
            } label: {
                Image(systemName: "xmark.circle.fill")
                    .foregroundStyle(Palette.text4)
                    .frame(minWidth: 44, minHeight: 44)
            }
        }
        .listRowBackground(running ? Palette.accentWash : Palette.raised)
    }

    /// Running progress: 3pt accent ring over a neutral track, with the percentage inside.
    private var ring: some View {
        ZStack {
            Circle().stroke(Palette.fill2, lineWidth: 3)
            Circle()
                .trim(from: 0, to: min(max(model.progress, 0.02), 1))
                .stroke(Palette.accent, style: StrokeStyle(lineWidth: 3, lineCap: .round))
                .rotationEffect(.degrees(-90))
            Text("\(Int((model.progress * 100).rounded()))%")
                .font(.caption.monospacedDigit())
                .foregroundStyle(Palette.text2)
        }
        .frame(width: 40, height: 40)
    }
}

struct HistoryRow: View {
    @Bindable var model: StudioModel
    let result: ResultItem
    var zoom: Namespace.ID
    var onDelete: () -> Void

    @State private var image: UIImage?
    @State private var photoSave = PhotoSave()

    var body: some View {
        HStack(spacing: 12) {
            thumbnail
            VStack(alignment: .leading, spacing: 4) {
                Text(result.title)
                    .font(.subheadline)
                    .lineLimit(2)
                    .foregroundStyle(Palette.text1)
                HStack(spacing: 6) {
                    Text("\(result.workflow), \(result.media)")
                        .font(.footnote)
                        .foregroundStyle(Palette.text3)
                    if result.asset.type == "temp" { tempBadge }
                }
            }
        }
        .padding(.vertical, 4)
        .task(id: ThumbnailLoad(id: result.id, connected: model.connection == .connected)) {
            // Kept results can outlive a connection; one that failed offline loads on reconnect.
            if image == nil, result.media == "image" { image = await model.thumbnail(for: result, maxPixel: 240) }
        }
        .contextMenu {
            if result.media == "image" {
                Button {
                    Task { await saveToPhotos() }
                } label: {
                    Label("Save to Photos", systemImage: "square.and.arrow.down")
                }
                ShareLink(
                    item: SharedResultImage(server: model.serverURL, asset: result.asset),
                    preview: SharePreview(result.asset.filename, image: Image(uiImage: image ?? sharePlaceholderImage))
                ) {
                    Label("Share", systemImage: "square.and.arrow.up")
                }
            }
            if model.canDelete(result) {
                Button(role: .destructive) {
                    onDelete()
                } label: {
                    Label("Delete", systemImage: "trash")
                }
            }
        }
        .photoSave(photoSave)
    }

    @ViewBuilder
    private var thumbnail: some View {
        Group {
            if let image {
                Image(uiImage: image).resizable().aspectRatio(contentMode: .fill)
            } else {
                Palette.fill2
                    .overlay {
                        if result.media != "image" {
                            Image(systemName: result.media == "video" ? "film" : "waveform")
                                .foregroundStyle(Palette.text3)
                                .accessibilityHidden(true)
                        }
                    }
            }
        }
        .frame(width: 72, height: 72)
        .clipShape(.rect(cornerRadius: 12, style: .continuous))
        .matchedTransitionSource(id: result.id, in: zoom)
    }

    private var tempBadge: some View {
        Text("Temp")
            .font(.caption2)
            .foregroundStyle(Palette.text2)
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .background(Palette.fill2, in: .capsule)
    }

    private func saveToPhotos() async {
        guard let data = await model.originalData(for: result) else { return }
        await photoSave.save(data)
    }
}
