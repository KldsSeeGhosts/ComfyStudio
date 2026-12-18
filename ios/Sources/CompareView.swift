import SwiftUI

/// Opened from the viewer with the current image as A: pick B from a grid of takes.
struct ComparePicker: View {
    let model: StudioModel
    let base: ResultItem
    @Environment(\.dismiss) private var dismiss
    @ScaledMetric(relativeTo: .body) private var minTile: CGFloat = 96

    private var candidates: [ResultItem] {
        model.results.filter { $0.media == "image" && $0.id != base.id }
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: minTile), spacing: 4)], spacing: 4) {
                    ForEach(candidates) { result in
                        NavigationLink(value: result.id) {
                            CompareImage(model: model, result: result, maxPixel: 300, fill: true)
                                .aspectRatio(1, contentMode: .fit)
                                .clipShape(.rect(cornerRadius: 8, style: .continuous))
                                .contentShape(.rect)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(result.title)
                        .accessibilityHint("Compares it with the take you were viewing")
                    }
                }
                .padding(16)
            }
            .background(Palette.ground)
            .navigationTitle("Compare with")
            .navigationBarTitleDisplayMode(.inline)
            .navigationDestination(for: String.self) { id in
                if let result = model.results.first(where: { $0.id == id }) {
                    CompareView(model: model, first: base, second: result)
                } else {
                    ContentUnavailableView("Take unavailable", systemImage: "photo")
                }
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close") { dismiss() }
                }
            }
        }
        .presentationBackground(Palette.ground)
    }
}

/// Two takes, A and B, side by side, split by a draggable line, or toggled in place: the
/// desktop compare modes. Each take names its workflow, so runs across workflows read apart.
struct CompareView: View {
    enum Mode: String, CaseIterable {
        case sideBySide = "Side by side"
        case split = "Split"
        case toggle = "Toggle"
    }

    let model: StudioModel
    let first: ResultItem
    let second: ResultItem
    @State private var mode = Mode.sideBySide
    @State private var showsB = false
    @State private var split: CGFloat = 0.5
    @State private var toggles = 0

    var body: some View {
        VStack(spacing: 12) {
            Picker("Comparison mode", selection: $mode) {
                ForEach(Mode.allCases, id: \.self) { Text($0.rawValue) }
            }
            .pickerStyle(.segmented)

            GeometryReader { proxy in
                let wide = proxy.size.width > proxy.size.height
                switch mode {
                case .sideBySide:
                    let layout = wide ? AnyLayout(HStackLayout(spacing: 8)) : AnyLayout(VStackLayout(spacing: 8))
                    layout {
                        panel(first, label: "A")
                        panel(second, label: "B")
                    }
                case .split:
                    splitView(size: proxy.size)
                case .toggle:
                    ZStack {
                        panel(first, label: "A")
                            .opacity(showsB ? 0 : 1)
                            .accessibilityHidden(showsB)
                        panel(second, label: "B")
                            .opacity(showsB ? 1 : 0)
                            .accessibilityHidden(!showsB)
                    }
                    .contentShape(.rect)
                    .onTapGesture {
                        showsB.toggle()
                        toggles += 1
                    }
                    .accessibilityAddTraits(.isButton)
                    .accessibilityHint("Switches between A and B")
                }
            }
        }
        .padding(16)
        .background(Palette.ground)
        .navigationTitle("Compare")
        .navigationBarTitleDisplayMode(.inline)
        .animation(Motion.snappy, value: mode)
        .animation(.easeOut(duration: Motion.fast), value: showsB)
        .sensoryFeedback(.selection, trigger: toggles)
        .sensoryFeedback(.selection, trigger: mode)
    }

    /// B over A, cut at a vertical line you drag; labels stay in their corners.
    private func splitView(size: CGSize) -> some View {
        ZStack {
            CompareImage(model: model, result: first, maxPixel: 2048)
            CompareImage(model: model, result: second, maxPixel: 2048)
                .mask(alignment: .leading) {
                    Rectangle().frame(width: size.width * split)
                }
            Rectangle()
                .fill(Palette.glassInk)
                .frame(width: 2)
                .shadow(color: .black.opacity(0.4), radius: 2)
                .overlay {
                    Circle()
                        .fill(Palette.glass)
                        .frame(width: 32, height: 32)
                        .overlay {
                            Image(systemName: "arrow.left.and.right")
                                .font(.studio(.caption, strong: true))
                                .foregroundStyle(Palette.glassInk)
                        }
                }
                .position(x: size.width * split, y: size.height / 2)
        }
        .overlay(alignment: .topLeading) { badge("B", second).padding(8) }
        .overlay(alignment: .topTrailing) { badge("A", first).padding(8) }
        .clipShape(.rect(cornerRadius: 12, style: .continuous))
        .contentShape(.rect)
        .gesture(
            DragGesture(minimumDistance: 0)
                .onChanged { value in
                    split = min(max(value.location.x / max(size.width, 1), 0), 1)
                }
        )
        .accessibilityElement()
        .accessibilityLabel("Split comparison")
        .accessibilityValue("\(Int(split * 100)) percent B")
        .accessibilityAdjustableAction { direction in
            switch direction {
            case .increment: split = min(split + 0.1, 1)
            case .decrement: split = max(split - 0.1, 0)
            @unknown default: break
            }
        }
    }

    private func panel(_ result: ResultItem, label: String) -> some View {
        CompareImage(model: model, result: result, maxPixel: 2048)
            .clipShape(.rect(cornerRadius: 12, style: .continuous))
            .overlay(alignment: .topLeading) { badge(label, result).padding(8) }
            .accessibilityElement()
            .accessibilityLabel("Take \(label), \(GalleryQuery.label(for: result.workflow)), \(result.title)")
    }

    private func badge(_ label: String, _ result: ResultItem) -> some View {
        HStack(spacing: 6) {
            Text(label).fontWeight(.bold)
            Text(GalleryQuery.label(for: result.workflow))
                .lineLimit(1)
                .foregroundStyle(Palette.glassMuted)
                .frame(maxWidth: 150, alignment: .leading)
                .fixedSize()
        }
        .font(.studio(.caption, strong: true))
        .foregroundStyle(Palette.glassInk)
        .padding(.horizontal, 9)
        .frame(height: 24)
        .background(Palette.glass, in: .capsule)
        .accessibilityHidden(true)
    }
}

private struct CompareImage: View {
    let model: StudioModel
    let result: ResultItem
    let maxPixel: CGFloat
    var fill = false
    @State private var image: UIImage?
    @State private var finished = false

    var body: some View {
        Palette.well
            .overlay {
                if let image {
                    Image(uiImage: image)
                        .resizable()
                        .aspectRatio(contentMode: fill ? .fill : .fit)
                        .transition(.opacity)
                } else if finished {
                    Image(systemName: "photo")
                        .foregroundStyle(Palette.text3)
                        .accessibilityLabel("Image unavailable")
                } else {
                    DitherField(look: .loading, cell: 6)
                }
            }
            .clipped()
            .animation(.easeOut(duration: Motion.ui), value: image != nil)
            .task(id: ThumbnailLoad(id: result.id, connected: model.connection == .connected)) {
                guard image == nil else { return }
                finished = false
                image = await model.thumbnail(for: result, maxPixel: maxPixel)
                if !Task.isCancelled { finished = true }
            }
    }
}
