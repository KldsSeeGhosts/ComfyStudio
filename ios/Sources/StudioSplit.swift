import SwiftUI

// MARK: - Studio layout by available space (design spec 4.3.3)

/// Studio picks its layout from the space its window gives it, never from the device,
/// orientation, idiom or size class. iPhone Duo resizes the app between its outer and inner
/// display, so the same check covers the folded phone, the unfolded phone, iPad multitasking
/// and iPhone landscape.
enum StudioLayout: Equatable {
    /// One column: well, status, segmented controls, dock.
    case stacked
    /// Controls and queue in a leading pane of the given width, the well and gallery beside it.
    case split(controlsWidth: CGFloat)

    /// Below this width the controls pane and the stage would both be too narrow to use.
    static let splitMinWidth: CGFloat = 600

    init(size: CGSize) {
        if size.width < Self.splitMinWidth {
            self = .stacked
        } else {
            self = .split(controlsWidth: size.width < 900 ? 380 : 400)
        }
    }
}

// MARK: - Controls pane (leading)

/// Prompt, queue, Model and Sampling as stacked sections in one scroll view, with the dock
/// pinned to the bottom of the pane. No segmented control: there is room for all of it.
struct ControlsPane: View {
    @Bindable var model: StudioModel

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                section("Prompt") {
                    ControlsArea(model: model, tab: .constant(0))
                }
                if !model.queueEntries.isEmpty {
                    section("Queue", count: "\(model.queueEntries.count)") {
                        QueueCard(model: model)
                            .padding(.horizontal, 16)
                    }
                    .transition(.opacity)
                }
                if hasModelControls {
                    section("Model") {
                        ControlsArea(model: model, tab: .constant(1))
                    }
                }
                section("Sampling") {
                    ControlsArea(model: model, tab: .constant(2))
                }
            }
            .padding(.top, 12)
            .animation(Motion.smooth, value: model.queueEntries.isEmpty)
        }
        .scrollDismissesKeyboard(.interactively)
        .safeAreaInset(edge: .bottom) {
            Dock(model: model)
                .padding(.horizontal, 16)
                .padding(.bottom, 8)
        }
    }

    private var hasModelControls: Bool {
        !ControlGrouping.modelControls(model.controls).isEmpty || !ControlGrouping.loras(model.controls).isEmpty
    }

    private func section<Content: View>(_ title: String, count: String? = nil, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionLabel(text: title, count: count)
                .padding(.horizontal, 16)
            content()
        }
    }
}

/// The running run and everything waiting, each cancellable, in one card.
struct QueueCard: View {
    @Bindable var model: StudioModel

    var body: some View {
        VStack(spacing: 0) {
            ForEach(Array(model.queueEntries.enumerated()), id: \.element.id) { index, entry in
                if index > 0 {
                    Divider().overlay(Palette.separator)
                }
                QueueRow(model: model, promptId: entry.promptId, position: entry.position, running: entry.running)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 8)
                    .background(entry.running ? Palette.accentWash : .clear)
            }
        }
        .background(Palette.raised, in: .rect(cornerRadius: 16, style: .continuous))
        .clipShape(.rect(cornerRadius: 16, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .strokeBorder(Palette.separator, lineWidth: 0.5)
        }
    }
}

extension StudioModel {
    struct QueueEntry: Identifiable, Equatable {
        let promptId: String
        let position: Int
        let running: Bool
        var id: String { promptId }
    }

    /// Running first, then waiting runs in server order, numbered from 1 within each.
    var queueEntries: [QueueEntry] {
        let running = queue.queueRunning.enumerated().map {
            QueueEntry(promptId: $0.element.promptId, position: $0.offset + 1, running: true)
        }
        let waiting = queue.queuePending.enumerated().map {
            QueueEntry(promptId: $0.element.promptId, position: $0.offset + 1, running: false)
        }
        return running + waiting
    }
}

// MARK: - Stage pane (trailing)

/// The well with the live or newest image, the status line, and the session's images below
/// it, newest first. Tapping any of them opens the full screen viewer.
struct StagePane: View {
    @Bindable var model: StudioModel
    var zoom: Namespace.ID
    var onOpenWell: () -> Void
    var onOpenResult: (String) -> Void

    /// Under this height the well needs all of it, so the gallery stays in History.
    private static let galleryMinPaneHeight: CGFloat = 560

    var body: some View {
        GeometryReader { proxy in
            let showsGallery = proxy.size.height >= Self.galleryMinPaneHeight
            VStack(spacing: 0) {
                Well(model: model, zoom: zoom, onOpen: onOpenWell)
                    .frame(height: wellHeight(paneHeight: proxy.size.height, showsGallery: showsGallery))
                    .padding(.horizontal, 20)
                    .padding(.top, 12)
                StatusLine(model: model)
                    .padding(.horizontal, 20)
                if showsGallery {
                    StageGallery(model: model, zoom: zoom, onOpen: onOpenResult)
                } else {
                    Spacer(minLength: 0)
                }
            }
            .animation(Motion.smooth, value: showsGallery)
        }
    }

    /// With the gallery the well takes about 60 percent of the pane; without it, all of it.
    private func wellHeight(paneHeight: CGFloat, showsGallery: Bool) -> CGFloat {
        let chrome: CGFloat = 12 + 28 // top padding and status line
        let available = max(paneHeight - chrome, 220)
        return showsGallery ? max(available * 0.6, 300) : available - 12
    }
}

/// Square thumbnails, newest at the top left, in the same order as History. New images slide
/// in at the front, so the grid never reshuffles while Auto or a batch is running.
struct StageGallery: View {
    @Bindable var model: StudioModel
    var zoom: Namespace.ID
    var onOpen: (String) -> Void

    /// Enough for a long Auto session; History has the rest.
    private static let limit = 60

    private var images: [ResultItem] {
        Array(model.results.lazy.filter { $0.media == "image" }.prefix(Self.limit))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionLabel(text: "Recent", count: images.isEmpty ? nil : "\(images.count)")
                .padding(.horizontal, 20)
                .padding(.top, 8)
            if images.isEmpty {
                Text("Images you generate appear here.")
                    .font(.footnote)
                    .foregroundStyle(Palette.text3)
                    .padding(.horizontal, 20)
                Spacer(minLength: 0)
            } else {
                ScrollView {
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 96), spacing: 6)], spacing: 6) {
                        ForEach(images) { result in
                            GalleryTile(
                                model: model,
                                result: result,
                                zoom: zoom,
                                // The well is already the zoom source for the newest image.
                                isTransitionSource: result.id != images.first?.id
                            )
                            .onTapGesture { onOpen(result.id) }
                        }
                    }
                    .padding(.horizontal, 20)
                    .padding(.bottom, 16)
                    .animation(Motion.snappy, value: images.map(\.id))
                }
                .scrollIndicators(.hidden)
            }
        }
    }
}

private struct GalleryTile: View {
    @Bindable var model: StudioModel
    let result: ResultItem
    var zoom: Namespace.ID
    var isTransitionSource: Bool
    @State private var image: UIImage?

    var body: some View {
        Color.clear
            .aspectRatio(1, contentMode: .fit)
            .overlay {
                if let image {
                    Image(uiImage: image)
                        .resizable()
                        .aspectRatio(contentMode: .fill)
                        .transition(.opacity)
                } else {
                    Palette.fill2
                }
            }
            .clipShape(.rect(cornerRadius: 8, style: .continuous))
            .contentShape(.rect(cornerRadius: 8, style: .continuous))
            .modifier(GalleryZoomSource(id: result.id, zoom: zoom, enabled: isTransitionSource))
            .animation(.easeOut(duration: Motion.ui), value: image != nil)
            .task(id: result.id) {
                image = await model.thumbnail(for: result, maxPixel: 240)
            }
            .accessibilityElement()
            .accessibilityLabel(result.title)
            .accessibilityAddTraits(.isButton)
            .accessibilityHint("Opens the image")
    }
}

private struct GalleryZoomSource: ViewModifier {
    let id: String
    var zoom: Namespace.ID
    var enabled: Bool

    func body(content: Content) -> some View {
        if enabled {
            content.matchedGalleryZoomSource(id: id, in: zoom)
        } else {
            content
        }
    }
}
