import SwiftUI

/// Opened from the viewer with the current image as A.
struct ComparePicker: View {
    let model: StudioModel
    let base: ResultItem
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                ForEach(model.results.filter { $0.media == "image" && $0.id != base.id }) { result in
                    NavigationLink(value: result.id) {
                        HStack(spacing: 12) {
                            CompareImage(model: model, result: result, maxPixel: 120)
                                .frame(width: 64, height: 56)
                                .clipShape(.rect(cornerRadius: 8))
                                .accessibilityHidden(true)
                            VStack(alignment: .leading, spacing: 4) {
                                Text(result.title).lineLimit(2).foregroundStyle(Palette.text1)
                                Text(result.asset.filename).font(.footnote).foregroundStyle(Palette.text3)
                            }
                        }
                    }
                    .listRowBackground(Palette.raised)
                }
            }
            .scrollContentBackground(.hidden)
            .background(Palette.ground)
            .navigationTitle("Choose a second image")
            .navigationBarTitleDisplayMode(.inline)
            .navigationDestination(for: String.self) { id in
                if let result = model.results.first(where: { $0.id == id }) {
                    CompareView(model: model, first: base, second: result)
                } else {
                    ContentUnavailableView("Image unavailable", systemImage: "photo")
                }
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close") { dismiss() }
                }
            }
        }
    }
}

private struct CompareView: View {
    enum Mode: String, CaseIterable {
        case sideBySide = "Side by side"
        case toggle = "Toggle"
    }

    enum ImageChoice: String, CaseIterable {
        case a = "A"
        case b = "B"
    }

    let model: StudioModel
    let first: ResultItem
    let second: ResultItem
    @State private var mode = Mode.sideBySide
    @State private var choice = ImageChoice.a

    var body: some View {
        VStack(spacing: 12) {
            Picker("Comparison mode", selection: $mode) {
                ForEach(Mode.allCases, id: \.self) { Text($0.rawValue) }
            }
            .pickerStyle(.segmented)

            switch mode {
            case .sideBySide:
                HStack(spacing: 8) {
                    panel(first, label: "A")
                    panel(second, label: "B")
                }
            case .toggle:
                ZStack {
                    panel(first, label: "A")
                        .opacity(choice == .a ? 1 : 0)
                        .accessibilityHidden(choice != .a)
                    panel(second, label: "B")
                        .opacity(choice == .b ? 1 : 0)
                        .accessibilityHidden(choice != .b)
                }
                Picker("Show image", selection: $choice) {
                    ForEach(ImageChoice.allCases, id: \.self) { Text($0.rawValue) }
                }
                .pickerStyle(.segmented)
            }
        }
        .padding(16)
        .background(Palette.ground)
        .navigationTitle("Compare")
        .navigationBarTitleDisplayMode(.inline)
    }

    private func panel(_ result: ResultItem, label: String) -> some View {
        VStack(spacing: 8) {
            CompareImage(model: model, result: result, maxPixel: 2048)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .clipShape(.rect(cornerRadius: 12))
                .accessibilityLabel("Image \(label), \(result.title)")
            Label {
                Text(result.asset.filename).lineLimit(1)
            } icon: {
                Text(label)
                    .fontWeight(.semibold)
                    .foregroundStyle(Palette.accentText)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(Palette.accentWash, in: .capsule)
            }
            .font(.footnote)
            .foregroundStyle(Palette.text2)
        }
    }
}

private struct CompareImage: View {
    let model: StudioModel
    let result: ResultItem
    let maxPixel: CGFloat
    @State private var image: UIImage?
    @State private var finished = false

    var body: some View {
        Palette.well
            .overlay {
                if let image {
                    Image(uiImage: image)
                        .resizable()
                        .aspectRatio(contentMode: .fit)
                } else if finished {
                    Image(systemName: "photo")
                        .foregroundStyle(Palette.text3)
                        .accessibilityLabel("Image unavailable")
                } else {
                    ProgressView()
                        .controlSize(.small)
                }
            }
            .task(id: ThumbnailLoad(id: result.id, connected: model.connection == .connected)) {
                guard image == nil else { return }
                finished = false
                image = await model.thumbnail(for: result, maxPixel: maxPixel)
                if !Task.isCancelled { finished = true }
            }
    }
}
