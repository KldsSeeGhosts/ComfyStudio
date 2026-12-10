import SwiftUI
import UIKit

// MARK: - Viewer (design spec section 4.5)

struct ViewerView: View {
    @Bindable var model: StudioModel
    var resultId: String?
    var zoom: Namespace.ID

    @Environment(\.dismiss) private var dismiss
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    @State private var currentId: String?
    @State private var zoomed = false
    @State private var chrome = true
    @State private var confirmingDelete = false
    @State private var photoSave = PhotoSave()
    @State private var preview: UIImage?
    @State private var banner: String?
    @State private var deletions = 0
    @State private var promptActions = 0
    @State private var comparing: ResultItem?
    /// The newest image you have seen. Anything in front of it landed while you looked elsewhere.
    @State private var seenNewest: String?
    /// True while the newest image is on screen. A new image then replaces it, so Auto and
    /// batch runs play through in full screen. Paging back to an older image stops following
    /// until you page forward to the newest again.
    @State private var following: Bool

    init(model: StudioModel, resultId: String? = nil, zoom: Namespace.ID) {
        self.model = model
        self.resultId = resultId
        self.zoom = zoom
        let images = model.results.filter { $0.media == "image" }
        let start = images.contains { $0.id == resultId } ? resultId : images.first?.id
        _currentId = State(initialValue: start)
        _following = State(initialValue: start == images.first?.id)
        _seenNewest = State(initialValue: images.first?.id)
    }

    private var pages: [ResultItem] { model.results.filter { $0.media == "image" } }
    private var current: ResultItem? { pages.first { $0.id == currentId } ?? pages.first }

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            pager
        }
        .overlay(alignment: .top) {
            VStack(spacing: 8) {
                bannerView
                newestPill
            }
            .animation(Motion.snappy, value: showsNewestPill)
        }
        .navigationBarTitleDisplayMode(.inline)
        .toolbarVisibility(chrome ? .visible : .hidden, for: .navigationBar, .bottomBar)
        .toolbarVisibility(.hidden, for: .tabBar)
        .toolbarColorScheme(.dark, for: .navigationBar, .bottomBar)
        .toolbar { toolbarContent }
        .navigationTransition(.zoom(sourceID: current?.id ?? "", in: zoom))
        .confirmDelete(isPresented: $confirmingDelete) { await deleteCurrent() }
        .sheet(item: $comparing) { result in
            ComparePicker(model: model, base: result)
        }
        .photoSave(photoSave)
        .sensoryFeedback(.warning, trigger: deletions)
        .sensoryFeedback(.selection, trigger: promptActions)
        .onChange(of: currentId) {
            zoomed = false
            preview = nil
            banner = nil
            following = currentId == pages.first?.id
            if following { seenNewest = pages.first?.id }
        }
        .onChange(of: pages.first?.id) { old, newest in
            guard let newest, newest != old, following, !zoomed else { return }
            withAnimation(pageAnimation) { currentId = newest }
        }
        // In two panes the prompt can keep focus; its keyboard bar would sit over the image.
        .onAppear { dismissKeyboard() }
    }

    /// Paging to a new image: a slide, or a cut with Reduce Motion on.
    private var pageAnimation: Animation? { reduceMotion ? nil : Motion.smooth }

    // MARK: Pager

    private var pager: some View {
        ScrollView(.horizontal) {
            LazyHStack(spacing: 0) {
                ForEach(pages) { result in
                    ViewerPage(
                        model: model,
                        result: result,
                        isCurrent: result.id == current?.id,
                        zoomed: $zoomed,
                        onToggleChrome: toggleChrome,
                        onImage: { preview = $0 }
                    )
                    .containerRelativeFrame([.horizontal, .vertical])
                }
            }
            .scrollTargetLayout()
        }
        .scrollTargetBehavior(.paging)
        .scrollPosition(id: $currentId)
        .scrollDisabled(zoomed)
        .scrollIndicators(.hidden)
        .background(.black)
    }

    // MARK: Chrome

    @ToolbarContentBuilder
    private var toolbarContent: some ToolbarContent {
        ToolbarItem(placement: .principal) {
            Text(title).font(.footnote)
        }
        ToolbarItemGroup(placement: .bottomBar) {
            if let current {
                Button {
                    Task { await saveToPhotos(current) }
                } label: {
                    Image(systemName: photoSave.symbol)
                        .contentTransition(.symbolEffect(.replace))
                }
                .disabled(photoSave.state == .saving)
                .accessibilityLabel("Save to Photos")

                ShareLink(
                    item: SharedResultImage(server: model.serverURL, asset: current.asset),
                    preview: SharePreview(current.asset.filename, image: Image(uiImage: preview ?? sharePlaceholderImage))
                ) {
                    Image(systemName: "square.and.arrow.up")
                }
                .accessibilityLabel("Share")

                let text = model.promptText(of: current)
                if text != nil || model.canReuseSettings(of: current) {
                    Menu {
                        if let text {
                            Section(String(text.prefix(160))) {
                                Button {
                                    reuse(current, settings: false)
                                } label: {
                                    Label("Use this prompt", systemImage: "text.insert")
                                }
                                Button {
                                    UIPasteboard.general.string = text
                                    promptActions += 1
                                } label: {
                                    Label("Copy prompt", systemImage: "doc.on.doc")
                                }
                            }
                        }
                        if model.canReuseSettings(of: current) {
                            Button {
                                reuse(current, settings: true)
                            } label: {
                                Label("Reuse run settings", systemImage: "slider.horizontal.3")
                            }
                        }
                    } label: {
                        Image(systemName: "text.quote")
                    }
                    .accessibilityLabel("Prompt")
                }

                if pages.count > 1 {
                    Button {
                        comparing = current
                    } label: {
                        Image(systemName: "rectangle.split.2x1")
                    }
                    .accessibilityLabel("Compare images")
                }

                if model.canDelete(current) {
                    Button {
                        confirmingDelete = true
                    } label: {
                        Image(systemName: "trash")
                    }
                    .accessibilityLabel("Delete image")
                }
            }
        }
    }

    /// How many images are newer than the newest one you saw; 0 if that one is gone.
    private var unseen: Int {
        guard let seenNewest else { return 0 }
        return pages.firstIndex { $0.id == seenNewest } ?? 0
    }

    private var showsNewestPill: Bool { unseen > 0 && currentId != pages.first?.id }

    /// Paged back or zoomed in while Auto or a batch keeps going: say so, one tap to the newest.
    @ViewBuilder
    private var newestPill: some View {
        if showsNewestPill {
            Button {
                zoomed = false
                withAnimation(pageAnimation) { currentId = pages.first?.id }
            } label: {
                Label(unseen == 1 ? "1 new image" : "\(unseen) new images", systemImage: "arrow.left.to.line")
                    .font(.footnote.weight(.medium).monospacedDigit())
                    .foregroundStyle(Palette.glassInk)
                    .padding(.horizontal, 12)
                    .frame(height: 32)
                    .background(Palette.glass, in: .capsule)
                    .contentShape(.capsule)
            }
            .buttonStyle(.plain)
            .transition(reduceMotion ? .opacity : .opacity.combined(with: .move(edge: .top)))
            .accessibilityHint("Shows the newest image")
        }
    }

    @ViewBuilder
    private var bannerView: some View {
        if let text = banner {
            Text(text)
                .font(.footnote)
                .foregroundStyle(Palette.fault)
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .background(Palette.raised, in: .capsule)
                .padding(.top, 8)
        }
    }

    private var title: String {
        guard let created = current?.created else { return "Image" }
        if Calendar.current.isDateInToday(created) {
            return "Today \(created.formatted(date: .omitted, time: .shortened))"
        }
        if Calendar.current.isDateInYesterday(created) {
            return "Yesterday \(created.formatted(date: .omitted, time: .shortened))"
        }
        return created.formatted(date: .abbreviated, time: .shortened)
    }

    private func toggleChrome() {
        withAnimation(Motion.linear) { chrome.toggle() }
    }

    // MARK: Actions

    /// Back to Studio with this image's prompt in the composer.
    private func reuse(_ result: ResultItem, settings: Bool) {
        guard settings ? model.reuseSettings(of: result) : model.reusePrompt(of: result) else { return }
        promptActions += 1
        dismiss()
        model.selectedTab = 0
    }

    private func saveToPhotos(_ result: ResultItem) async {
        guard let data = await model.originalData(for: result) else {
            banner = "Couldn't load this image."
            return
        }
        if await !photoSave.save(data) { banner = "Couldn't save the image." }
    }

    /// Deletes the current page and moves to the next one, or leaves when it was the last.
    private func deleteCurrent() async {
        guard let result = current, let index = pages.firstIndex(where: { $0.id == result.id }) else { return }
        do {
            try await model.delete(result)
        } catch {
            banner = (error as? ComfyError)?.errorDescription ?? error.localizedDescription
            return
        }
        deletions += 1
        let remaining = pages
        guard !remaining.isEmpty else {
            dismiss()
            return
        }
        withAnimation(Motion.snappy) {
            currentId = remaining[min(index, remaining.count - 1)].id
        }
    }
}

// MARK: - One page

/// The cached thumbnail paints at once, then the full image crossfades in over 200ms.
private struct ViewerPage: View {
    @Bindable var model: StudioModel
    let result: ResultItem
    let isCurrent: Bool
    @Binding var zoomed: Bool
    var onToggleChrome: () -> Void
    var onImage: (UIImage) -> Void

    @State private var thumbnail: UIImage?
    @State private var full: UIImage?
    @State private var failed = false

    var body: some View {
        ZStack {
            Color.black
            if let image = full ?? thumbnail {
                ViewerZoomableImage(id: result.id, image: image, zoomed: $zoomed, onToggleChrome: onToggleChrome)
            } else if failed {
                VStack(spacing: 8) {
                    Image(systemName: "photo").font(.title).foregroundStyle(Palette.glassMuted)
                    Text("Couldn't load this image").font(.footnote).foregroundStyle(Palette.glassMuted)
                }
            } else {
                ProgressView().tint(Palette.glassMuted)
            }
        }
        .task(id: result.id) { await loadThumbnail() }
        .task(id: isCurrent) { await loadFull() }
    }

    private func loadThumbnail() async {
        guard thumbnail == nil else { return }
        if let image = await model.thumbnail(for: result, maxPixel: 480) {
            thumbnail = image
            onImage(image)
        } else if full == nil {
            failed = true
        }
    }

    /// Only the page on screen pays for the full-size decode; leaving drops it again.
    private func loadFull() async {
        guard isCurrent else {
            full = nil
            return
        }
        guard full == nil, let data = await model.originalData(for: result) else { return }
        let image = await Task.detached(priority: .userInitiated) {
            ImageDecoding.downsample(data, maxPixel: 4096)
        }.value
        guard let image, isCurrent else { return }
        full = image
        onImage(image)
    }
}
