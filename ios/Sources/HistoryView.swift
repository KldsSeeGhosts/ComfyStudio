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
                if model.results.isEmpty {
                    emptyState
                } else if filtered.isEmpty {
                    ContentUnavailableView.search
                } else {
                    list
                }
            }
            .navigationTitle("History")
            .navigationBarTitleDisplayMode(.large)
            .searchable(text: $searchText, prompt: "Search prompts")
            .refreshable { await model.refresh() }
            .navigationDestination(for: String.self) { id in
                ViewerView(model: model, resultId: id, zoom: zoom)
            }
            .confirmDelete(isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } })) {
                if let result = deleting { try? await model.delete(result) }
            }
        }
    }

    private var emptyState: some View {
        ContentUnavailableView {
            Text("Nothing here yet").font(.displayM)
        } description: {
            Text("Images you generate appear here.")
        } actions: {
            Button("Go to Studio") { model.selectedTab = 0 }
                .buttonStyle(.bordered)
                .tint(Palette.clayText)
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
            Section {
                ForEach(filtered) { result in
                    NavigationLink(value: result.id) {
                        HistoryRow(model: model, result: result, zoom: zoom) { deleting = result }
                    }
                    .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                        if model.canDelete(result) {
                            Button("Delete", systemImage: "trash", role: .destructive) {
                                deleting = result
                            }
                        }
                    }
                }
            } header: {
                SectionLabel(text: "This session", count: "\(model.results.count)")
            }
        }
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
                    Circle().fill(Palette.linen).frame(width: 40, height: 40)
                    Text("\(position)")
                        .font(.numeric)
                        .foregroundStyle(Palette.ink2)
                }
            }
            VStack(alignment: .leading, spacing: 2) {
                Text(running ? "Running" : "Waiting").font(.subheadline)
                Text(running ? "Step \(Int(model.progressValue)) of \(Int(model.progressMax))" : "In the queue")
                    .font(.footnote)
                    .foregroundStyle(Palette.ink3)
            }
            Spacer()
            Button {
                Task { await model.cancel(promptId: promptId) }
            } label: {
                Image(systemName: "xmark.circle.fill")
                    .foregroundStyle(Palette.inkOff)
                    .frame(minWidth: 44, minHeight: 44)
            }
        }
        .listRowBackground(running ? Palette.clayWash : Palette.vellum)
    }

    /// Running progress: 3pt ring, Spark over a Linen track, with the percentage inside.
    private var ring: some View {
        ZStack {
            Circle().stroke(Palette.linen, lineWidth: 3)
            Circle()
                .trim(from: 0, to: min(max(model.progress, 0.02), 1))
                .stroke(Palette.spark, style: StrokeStyle(lineWidth: 3, lineCap: .round))
                .rotationEffect(.degrees(-90))
            Text("\(Int((model.progress * 100).rounded()))%")
                .font(.caption.monospacedDigit())
                .foregroundStyle(Palette.ink2)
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
                    .foregroundStyle(Palette.ink)
                HStack(spacing: 6) {
                    Text("\(result.workflow), \(result.media)")
                        .font(.footnote)
                        .foregroundStyle(Palette.ink3)
                    if result.asset.type == "temp" { tempBadge }
                }
            }
        }
        .padding(.vertical, 4)
        .task(id: result.id) {
            image = await model.thumbnail(for: result, maxPixel: 240)
        }
        .contextMenu {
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
                Palette.linen
            }
        }
        .frame(width: 72, height: 72)
        .clipShape(.rect(cornerRadius: 14, style: .continuous))
        .matchedTransitionSource(id: result.id, in: zoom)
    }

    private var tempBadge: some View {
        Text("Temp")
            .font(.caption2)
            .foregroundStyle(Palette.clayText)
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .background(Palette.clayWash, in: .capsule)
    }

    private func saveToPhotos() async {
        guard let data = await model.originalData(for: result) else { return }
        await photoSave.save(data)
    }
}
