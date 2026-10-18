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
            image = ResultImageCache.shared.image(for: "\(result.id)@240")
        }
    }
}
