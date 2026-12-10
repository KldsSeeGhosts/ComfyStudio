import SwiftUI
import UIKit

// MARK: - Viewer (design spec section 4.5)

/// Page list and index math for the offset pager. The live page leads while a run
/// develops; inserting or removing it shifts indices but never the selected take.
enum ViewerPaging {
    static func visibleIds(isRunning: Bool, pageIds: [String], liveId: String) -> [String] {
        (isRunning ? [liveId] : []) + pageIds
    }

    /// The images limited to `scope`, in their own newest-first order; nil keeps them all.
    static func scoped(_ images: [ResultItem], to scope: [String]?) -> [ResultItem] {
        guard let scope else { return images }
        let allowed = Set(scope)
        return images.filter { allowed.contains($0.id) }
    }

    static func index(of currentId: String?, in ids: [String]) -> Int {
        guard let currentId, let index = ids.firstIndex(of: currentId) else { return 0 }
        return index
    }

    /// The only pages alive at once: the selected page and at most one neighbour on
    /// either side. Cold entry into a 200-take history therefore starts at most three
    /// original fetches, never one per take.
    static func liveIndices(selectedIndex: Int, count: Int) -> [Int] {
        guard count > 0 else { return [] }
        let selected = min(max(selectedIndex, 0), count - 1)
        return (max(0, selected - 1)...min(count - 1, selected + 1)).map { $0 }
    }

    static func liveIds(selectedId: String?, ids: [String]) -> [String] {
        liveIndices(selectedIndex: index(of: selectedId, in: ids), count: ids.count).map { ids[$0] }
    }

    /// Selection after the page list changes. An older take stays selected when the
    /// live slot appears or a newer take lands, unless following the newest, in
    /// which case a running view jumps to the live page. A vanished selection
    /// (deleted take, or the live slot leaving) lands on the newest remaining page.
    static func repairedSelection(
        selectedId: String?, ids: [String], isRunning: Bool, following: Bool, liveId: String
    ) -> String? {
        guard let selectedId, ids.contains(selectedId) else { return ids.first }
        if isRunning && following && selectedId != liveId { return liveId }
        return selectedId
    }

    /// Where a drag settles: one page over when the finger crossed the threshold,
    /// clamped to the first and last pages, otherwise back to the current page.
    static func settleIndex(currentIndex: Int, translation: CGFloat, width: CGFloat, count: Int) -> Int {
        guard count > 0, width > 0 else { return 0 }
        let clamped = min(max(currentIndex, 0), count - 1)
        let threshold = width * 0.22
        if translation < -threshold { return min(clamped + 1, count - 1) }
        if translation > threshold { return max(clamped - 1, 0) }
        return clamped
    }

    /// Finger translation shown while dragging. Movement toward a page that does not
    /// exist shows nothing, and the shown offset never exceeds one page.
    static func clampedDragTranslation(
        _ translation: CGFloat, currentIndex: Int, count: Int, width: CGFloat
    ) -> CGFloat {
        guard width > 0, count > 0 else { return 0 }
        let bounded = min(max(translation, -width), width)
        if currentIndex <= 0 { return min(bounded, 0) }
        if currentIndex >= count - 1 { return max(bounded, 0) }
        return bounded
    }
}

struct ViewerView: View {
    @Bindable var model: StudioModel
    var resultId: String?
    var zoom: Namespace.ID
    /// The ids to page through, newest first, when opened from a filtered gallery. Nil
    /// pages every image and leads with the live run while one develops.
    var scope: [String]?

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
    @State private var favorites = 0
    @State private var comparing: ResultItem?
    /// The newest image you have seen. Anything in front of it landed while you looked elsewhere.
    @State private var seenNewest: String?
    /// True while the newest image is on screen. A new image then replaces it, so Auto and
    /// batch runs play through in full screen. Paging back to an older image stops following
    /// until you page forward to the newest again.
    @State private var following: Bool

    init(model: StudioModel, resultId: String? = nil, zoom: Namespace.ID, scope: [String]? = nil) {
        self.model = model
        self.resultId = resultId
        self.zoom = zoom
        self.scope = scope
        let images = ViewerPaging.scoped(model.results.filter { $0.media == "image" }, to: scope)
        // The live run is the first page while it develops, before any finished image.
        let start: String?
        if resultId == StudioModel.livePageId {
            start = StudioModel.livePageId
        } else if images.contains(where: { $0.id == resultId }) {
            start = resultId
        } else if scope == nil, model.isRunning, images.isEmpty {
            start = StudioModel.livePageId
        } else {
            start = images.first?.id
        }
        _currentId = State(initialValue: start)
        _following = State(initialValue: start == StudioModel.livePageId || start == images.first?.id)
        _seenNewest = State(initialValue: images.first?.id)
    }

    @State private var editing = false
    @State private var editFraction: CGFloat = 0.55
    @State private var keyboardVisible = false
    /// Live finger translation while paging, as gesture state so it always returns
    /// to zero when the drag ends or is cancelled (the zoom scroll view can win a
    /// pan) instead of stranding the pages between whole pages. Pages follow it
    /// one to one, then settle on the selection change.
    @GestureState private var dragTranslation: CGFloat = 0

    private var pages: [ResultItem] {
        ViewerPaging.scoped(model.results.filter { $0.media == "image" }, to: scope)
    }
    private var isLivePage: Bool { currentId == StudioModel.livePageId }
    private var current: ResultItem? {
        if isLivePage { return nil }
        return pages.first { $0.id == currentId } ?? pages.first
    }

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            // Editing refits the pager into the height above the panel, whole page aligned;
            // at large or with the keyboard, the strip pins and the pager leaves layout.
            GeometryReader { proxy in
                editingLayout(width: proxy.size.width, remaining: proxy.size.height)
            }
        }
        .overlay(alignment: .top) {
            VStack(spacing: 8) {
                bannerView
                newestPill
            }
            .animation(Motion.snappy, value: showsNewestPill)
        }
        .navigationBarTitleDisplayMode(.inline)
        .toolbarVisibility(chrome ? .visible : .hidden, for: .navigationBar)
        .toolbarVisibility(editing || !chrome ? .hidden : .visible, for: .bottomBar)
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
        .sensoryFeedback(.impact(weight: .light), trigger: favorites)
        .onChange(of: currentId) {
            zoomed = false
            preview = nil
            banner = nil
            let newestId = pages.first?.id
            following = isLivePage || currentId == newestId
            if currentId == newestId { seenNewest = newestId }
        }
        .onChange(of: pages.first?.id) { old, newest in
            guard let newest, newest != old, following, !zoomed, !isLivePage else { return }
            withAnimation(pageAnimation) { currentId = newest }
        }
        // The page list changes when the live page appears or leaves, and when takes land
        // or go. Keep the selection whole: preserve the older take unless following, jump
        // to the live page when following and a run starts, and land on the newest take
        // when the page under the viewer disappears.
        .onChange(of: pagingIds) { _, ids in
            repairPaging(ids)
        }
        // In two panes the prompt can keep focus; its keyboard bar would sit over the image.
        .onAppear { dismissKeyboard() }
    }

    /// Paging to a new image: a slide, or a cut with Reduce Motion on.
    private var pageAnimation: Animation? { reduceMotion ? nil : Motion.smooth }

    /// Pager above, Edit panel below, sharing the height the keyboard leaves. At the
    /// large detent or with the keyboard up the panel takes all of it (strip pinned).
    private func editingLayout(width: CGFloat, remaining: CGFloat) -> some View {
        let topHeight = editingTopHeight(remaining)
        return VStack(spacing: 0) {
            if topHeight > 0 {
                pager.frame(width: width, height: topHeight)
            }
            if editing {
                EditPanelContent(
                    model: model, fraction: $editFraction, keyboardVisible: $keyboardVisible,
                    containerHeight: remaining
                ) { editing = false }
                .frame(height: remaining - topHeight)
            }
        }
        .animation(Motion.snappy, value: editing)
        .animation(Motion.snappy, value: editFraction)
        .animation(Motion.snappy, value: keyboardVisible)
    }

    /// Selection repair for page-list changes (see the pagingIds onChange).
    private func repairPaging(_ ids: [String]) {
        let repaired = ViewerPaging.repairedSelection(
            selectedId: currentId, ids: ids, isRunning: model.isRunning && scope == nil,
            following: following, liveId: StudioModel.livePageId)
        guard repaired != currentId else { return }
        if currentId != nil, ids.contains(currentId ?? "") {
            withAnimation(pageAnimation) { currentId = repaired }
        } else {
            currentId = repaired
        }
    }

    private func editingTopHeight(_ remaining: CGFloat) -> CGFloat {
        guard editing else { return remaining }
        if keyboardVisible || editFraction >= 0.85 { return 0 }
        return remaining * (1 - editFraction)
    }

    // MARK: Pager

    private var pagingIds: [String] {
        ViewerPaging.visibleIds(isRunning: model.isRunning && scope == nil, pageIds: pages.map(\.id), liveId: StudioModel.livePageId)
    }

    /// Offset paging by whole pages, with only the selected page and its immediate
    /// neighbours alive. Each live page sits at its whole-page offset from the
    /// selection, derived from its index in the full id list, so the live slot
    /// appearing or leaving re-aligns to the same whole take instead of landing
    /// between pages. Page identity is the take id, so a page keeps its loaded
    /// state while the window slides. Animation keys on the selection only, so an
    /// insertion that preserves the older take does not slide.
    private var pager: some View {
        GeometryReader { proxy in
            let ids = pagingIds
            let index = ViewerPaging.index(of: currentId, in: ids)
            let liveIds = ViewerPaging.liveIds(selectedId: currentId, ids: ids)
            let drag = ViewerPaging.clampedDragTranslation(
                dragTranslation, currentIndex: index, count: ids.count, width: proxy.size.width)
            let stack = ZStack(alignment: .topLeading) {
                Color.black
                ForEach(liveIds, id: \.self) { pageId in
                    if let pageIndex = ids.firstIndex(of: pageId) {
                        pageView(pageId: pageId)
                            .frame(width: proxy.size.width, height: proxy.size.height)
                            .offset(x: CGFloat(pageIndex - index) * proxy.size.width + drag)
                    }
                }
            }
            .animation(pageAnimation, value: currentId)
            Group {
                if zoomed {
                    stack
                } else {
                    stack.gesture(pagingDrag(width: proxy.size.width, ids: ids, currentIndex: index))
                }
            }
            .frame(width: proxy.size.width, height: proxy.size.height, alignment: .topLeading)
        }
        .clipped()
        .background(.black)
    }

    @ViewBuilder
    private func pageView(pageId: String) -> some View {
        if pageId == StudioModel.livePageId {
            LivePageView(model: model, onToggleChrome: toggleChrome)
        } else if let result = pages.first(where: { $0.id == pageId }) {
            ViewerPage(
                model: model,
                result: result,
                isCurrent: pageId == currentId,
                zoomed: $zoomed,
                onToggleChrome: toggleChrome,
                onImage: { image in
                    // Only the selected page may become the share/save preview. An
                    // offscreen neighbour finishing its load must never replace it.
                    guard currentId == result.id else { return }
                    preview = image
                },
                onRemovedHistory: { moveAfterRemoval(of: result.id) }
            )
        }
    }

    private func pagingDrag(width: CGFloat, ids: [String], currentIndex: Int) -> some Gesture {
        DragGesture(minimumDistance: 12)
            .updating($dragTranslation) { value, state, _ in
                state = value.translation.width
            }
            .onEnded { value in
                let next = ViewerPaging.settleIndex(
                    currentIndex: currentIndex, translation: value.translation.width,
                    width: width, count: ids.count)
                withAnimation(pageAnimation) {
                    if ids.indices.contains(next), next != currentIndex {
                        currentId = ids[next]
                    }
                }
            }
    }

    // MARK: Chrome

    @ToolbarContentBuilder
    private var toolbarContent: some ToolbarContent {
        ToolbarItem(placement: .principal) {
            Text(title).font(.footnote)
        }
        ToolbarItemGroup(placement: .bottomBar) {
            Button {
                editFraction = 0.55
                editing = true
            } label: {
                // Pencil, not the sliders Reuse run settings uses: this opens the
                // editor panel for this picture in place; reuse copies settings
                // into the composer and leaves the viewer.
                Label("Edit", systemImage: "square.and.pencil")
            }
            .accessibilityLabel("Edit prompt and settings")
            .accessibilityHint("Opens the editor panel for this picture. Prompt, avoid, model and sampling. The picture stays above the editor.")

            if isLivePage, model.isRunning {
                Button {
                    Task { await model.stop() }
                } label: {
                    Image(systemName: "stop.circle")
                }
                .accessibilityLabel("Stop run")
            }

            if let current {
                let favorite = model.isFavorite(current)
                Button {
                    model.toggleFavorite(current)
                    favorites += 1
                } label: {
                    Image(systemName: favorite ? "heart.fill" : "heart")
                        .contentTransition(.symbolEffect(.replace))
                }
                .accessibilityLabel(favorite ? "Remove from favorites" : "Favorite")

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
                            Button {
                                vary(current)
                            } label: {
                                Label("Vary", systemImage: "dice")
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

    private var showsNewestPill: Bool { unseen > 0 && currentId != pages.first?.id && !isLivePage }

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

    /// After "Remove from history", page to the first remaining image (or the live page).
    /// `pages` already excludes the removed result because the model removal ran first.
    private func moveAfterRemoval(of removedId: String) {
        guard currentId == removedId else { return }
        currentId = pages.first?.id ?? (model.isRunning ? StudioModel.livePageId : nil)
    }

    private var title: String {
        if isLivePage { return "Live preview" }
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

    /// Back to Create with this take's settings and a new seed each run.
    private func vary(_ result: ResultItem) {
        guard model.vary(result) else { return }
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
/// A page with no picture yet says why: offline, connecting, missing, or couldn't load,
/// each with its action, instead of a spinner that never resolves.
private struct ViewerPage: View {
    @Bindable var model: StudioModel
    let result: ResultItem
    let isCurrent: Bool
    @Binding var zoomed: Bool
    var onToggleChrome: () -> Void
    var onImage: (UIImage) -> Void
    var onRemovedHistory: () -> Void = {}

    @State private var thumbnail: UIImage?
    @State private var full: UIImage?
    @State private var failed = false
    @State private var attempt = 0

    var body: some View {
        ZStack {
            Color.black
            if let image = full ?? thumbnail {
                ViewerZoomableImage(id: result.id, image: image, zoomed: $zoomed, onToggleChrome: onToggleChrome)
            } else {
                stateView
            }
        }
        .task(id: "\(result.id)-\(isCurrent)-\(attempt)-\(model.retryToken(for: result.id))") { await loadThumbnail() }
        .task(id: "\(isCurrent)-\(attempt)") { await loadFull() }
    }

    @ViewBuilder
    private var stateView: some View {
        if model.connection == .offline {
            plate(icon: "server.rack", title: "Offline",
                  sub: "This picture loads when ComfyUI is back.") {
                Button("Connect") { Task { await model.connect() } }
                    .buttonStyle(PagePlateButtonStyle())
            }
        } else if model.connection == .connecting {
            VStack(spacing: 10) {
                ProgressView().tint(Palette.glassMuted)
                Text("Connecting to \(model.serverName)")
                    .font(.footnote).foregroundStyle(Palette.glassMuted)
            }
        } else if let failure = model.assetFailure(for: result.id) {
            switch failure {
            case .missing:
                plate(icon: "exclamationmark.triangle", title: "File missing on the server", sub: nil) {
                    Button("Remove from history") { removeFromHistory() }
                        .buttonStyle(PagePlateButtonStyle())
                }
            case .failed(let reason):
                failedPlate(reason: reason)
            }
        } else if failed {
            failedPlate(reason: "Timed out")
        } else {
            VStack(spacing: 10) {
                ProgressView().tint(Palette.glassMuted)
                Text("Loading picture").font(.footnote).foregroundStyle(Palette.glassMuted)
            }
        }
    }

    private func failedPlate(reason: String) -> some View {
        plate(icon: "exclamationmark.triangle", title: "Couldn't load this picture", sub: reason) {
            Button("Try again") { retry() }
                .buttonStyle(PagePlateButtonStyle())
        }
    }

    private func plate<Content: View>(icon: String, title: String, sub: String?,
                                      @ViewBuilder action: () -> Content) -> some View {
        VStack(spacing: 10) {
            Image(systemName: icon).font(.title3).foregroundStyle(Palette.glassMuted)
            Text(title).font(.headline).foregroundStyle(Palette.glassInk)
                .multilineTextAlignment(.center)
            if let sub {
                Text(sub).font(.footnote).foregroundStyle(Palette.glassMuted)
                    .multilineTextAlignment(.center)
            }
            action()
        }
        .padding(24)
    }

    private func retry() {
        model.clearAssetFailure(for: result.id)
        failed = false
        attempt += 1
    }

    private func removeFromHistory() {
        model.removeFromHistory(result.id)
        onRemovedHistory()
    }

    private func loadThumbnail() async {
        if let thumbnail {
            // Relaunched when this page becomes current: offer the cached paint as
            // the preview again, since becoming current cleared it.
            if isCurrent, !Task.isCancelled { onImage(thumbnail) }
            return
        }
        if let image = await model.thumbnail(for: result, maxPixel: 480) {
            guard !Task.isCancelled else { return }
            thumbnail = image
            if isCurrent { onImage(image) }
        } else if full == nil, !Task.isCancelled, model.connection == .connected, model.assetFailure(for: result.id) == nil {
            // The bytes arrived but did not decode; fetch failures are recorded on the model.
            // A cancelled load (page churn) publishes nothing.
            failed = true
        }
    }

    /// Only the page on screen pays for the full-size decode; leaving drops it again.
    /// The bytes come through the model's coalesced fetch, so the thumbnail task
    /// starting at the same moment cannot send a second request for this original.
    private func loadFull() async {
        guard isCurrent else {
            full = nil
            return
        }
        guard full == nil, !Task.isCancelled,
              let data = await model.originalData(for: result), !Task.isCancelled else { return }
        let image = await Task.detached(priority: .userInitiated) {
            ImageDecoding.downsample(data, maxPixel: 4096)
        }.value
        guard let image, isCurrent, !Task.isCancelled else { return }
        full = image
        onImage(image)
    }
}

/// White pill on black with a dark label in both themes, 44 pt tall, for viewer page actions.
private struct PagePlateButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(Palette.mediaButtonInk)
            .padding(.horizontal, 16)
            .frame(minHeight: 44)
            .background(Palette.glassInk, in: .capsule)
            .contentShape(.capsule)
            .opacity(configuration.isPressed ? 0.8 : 1)
    }
}

// MARK: - Live page

/// The developing run as the viewer's first page: preview frame, step pill, progress line.
/// Before the first frame it says Queued, Starting, or that previews are off.
private struct LivePageView: View {
    @Bindable var model: StudioModel
    var onToggleChrome: () -> Void

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        ZStack {
            Color.black
            if let image = model.latestImage, !model.frames.isEmpty {
                Image(uiImage: image)
                    .resizable()
                    .aspectRatio(contentMode: .fit)
                    .animation(reduceMotion ? nil : Motion.easeOut, value: image)
            } else {
                VStack(spacing: 8) {
                    Text(headline).font(.headline).foregroundStyle(Palette.glassInk)
                    if model.settings.livePreview {
                        Text(subline).font(.footnote).foregroundStyle(Palette.glassMuted)
                    } else {
                        Text("Step previews are off").font(.footnote).foregroundStyle(Palette.glassMuted)
                    }
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 12)
                .background(Palette.glass, in: .rect(cornerRadius: 12, style: .continuous))
            }
        }
        .overlay(alignment: .topLeading) {
            LiveBadge(model: model).padding(12)
        }
        .overlay(alignment: .bottom) { progressLine }
        .contentShape(.rect)
        .onTapGesture { onToggleChrome() }
        .accessibilityElement(children: .combine)
        .accessibilityLabel(accessibilityText)
    }

    private var headline: String {
        if model.runState == .queued, model.frames.isEmpty { return "Queued" }
        return model.progressMax > 0
            ? "Step \(Int(model.progressValue)) / \(Int(model.progressMax))"
            : "Starting"
    }

    private var subline: String { "Waiting for the first preview frame" }

    private var accessibilityText: String {
        if model.runState == .queued, model.frames.isEmpty { return "Queued" }
        return model.progressMax > 0
            ? "Live preview, step \(Int(model.progressValue)) of \(Int(model.progressMax))"
            : "Live preview, starting"
    }

    private var progressLine: some View {
        GeometryReader { proxy in
            ZStack(alignment: .leading) {
                Rectangle().fill(Color.white.opacity(0.25))
                Rectangle()
                    .fill(Palette.accentSoft)
                    .frame(width: proxy.size.width * min(max(model.progress, 0), 1))
                    .animation(Motion.linear, value: model.progress)
            }
        }
        .frame(height: 3)
        .allowsHitTesting(false)
    }
}
