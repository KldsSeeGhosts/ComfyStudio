import SwiftUI

// MARK: - Stage (desktop `stage.rs`: the feed, newest first, live run on top)

/// The image side of Studio: a status row, the hero (the live run or the newest image), and
/// the session's other images in a grid, newest first. Narrow screens give the hero the full
/// width; wide ones put it beside the newest results so the grid shows from the first frame.
struct StageView: View {
    @Bindable var model: StudioModel
    var zoom: Namespace.ID
    var narrow: Bool
    var onOpenNewest: () -> Void
    var onOpen: (String) -> Void

    /// Enough for a long Auto session; History has the rest.
    private static let limit = 60

    private var images: [ResultItem] {
        Array(model.results.lazy.filter { $0.media == "image" }.prefix(Self.limit))
    }

    /// When nothing runs the hero is the newest image, so the grid starts after it.
    private var heroIsNewest: Bool { !model.isRunning && model.latestImage != nil }

    private var recent: [ResultItem] {
        heroIsNewest ? Array(images.dropFirst()) : images
    }

    var body: some View {
        GeometryReader { proxy in
            let metrics = StageMetrics(size: proxy.size, narrow: narrow)
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    StageHeader(model: model, imageCount: images.count)
                    if model.connection == .offline {
                        OfflineNotice(model: model)
                            .transition(.opacity)
                    }
                    if narrow {
                        hero(width: metrics.contentWidth, height: metrics.narrowHeroHeight(aspect: heroAspect))
                        grid(Array(recent), metrics: metrics)
                    } else {
                        bento(metrics: metrics)
                    }
                }
                .padding(.horizontal, metrics.pad)
                .padding(.top, 4)
                .padding(.bottom, 16)
                .animation(Motion.snappy, value: recent.map(\.id))
                .animation(Motion.snappy, value: model.connection == .offline)
            }
            .scrollIndicators(.hidden)
            .scrollDismissesKeyboard(.interactively)
            // Pull down to catch up with the server, or to try again when it was unreachable.
            .refreshable {
                if model.connection == .offline {
                    await model.connect()
                } else {
                    await model.refreshNow()
                }
            }
        }
    }

    /// The hero spans all but one column, square, with the next newest images stacked beside it.
    @ViewBuilder
    private func bento(metrics: StageMetrics) -> some View {
        let side = Array(recent.prefix(metrics.columns - 1))
        let rest = Array(recent.dropFirst(side.count))
        HStack(alignment: .top, spacing: metrics.gap) {
            hero(width: metrics.heroSide, height: metrics.heroSide)
            VStack(spacing: metrics.gap) {
                ForEach(side) { result in
                    tile(result, size: metrics.tile)
                }
            }
            .frame(width: metrics.tile, alignment: .top)
        }
        if !rest.isEmpty {
            grid(rest, metrics: metrics)
        }
    }

    private func grid(_ items: [ResultItem], metrics: StageMetrics) -> some View {
        LazyVGrid(
            columns: Array(repeating: GridItem(.fixed(metrics.tile), spacing: metrics.gap), count: metrics.columns),
            alignment: .leading,
            spacing: metrics.gap
        ) {
            ForEach(items) { result in
                tile(result, size: metrics.tile)
            }
        }
    }

    private func tile(_ result: ResultItem, size: CGFloat) -> some View {
        GalleryTile(model: model, result: result, zoom: zoom)
            .frame(width: size, height: size)
            .onTapGesture { onOpen(result.id) }
    }

    private func hero(width: CGFloat, height: CGFloat) -> some View {
        HeroTile(model: model, zoom: zoom, newestId: heroIsNewest ? images.first?.id : nil, onOpen: onOpenNewest)
            .frame(width: width, height: height)
    }

    /// Width over height of what the hero shows: the image, else the workflow's own size.
    private var heroAspect: CGFloat {
        if let image = model.latestImage, image.size.height > 0 {
            return image.size.width / image.size.height
        }
        if let size = model.targetSize { return size.width / size.height }
        return 1
    }
}

/// Column maths for the stage, from its width alone.
struct StageMetrics {
    let size: CGSize
    let narrow: Bool

    var pad: CGFloat { narrow ? 12 : 16 }
    var gap: CGFloat { 8 }
    var contentWidth: CGFloat { max(size.width - pad * 2, 100) }
    var columns: Int { narrow ? 3 : (contentWidth >= 600 ? 4 : 3) }
    var tile: CGFloat {
        floor((contentWidth - gap * CGFloat(columns - 1)) / CGFloat(columns))
    }
    var heroSide: CGFloat { tile * CGFloat(columns - 1) + gap * CGFloat(columns - 2) }

    /// Full width at the image's aspect, at most half the stage tall so the grid shows below.
    func narrowHeroHeight(aspect: CGFloat) -> CGFloat {
        let natural = contentWidth / max(aspect, 0.2)
        let cap = max(size.height * 0.5, 200)
        return min(max(natural, 180), cap)
    }
}

// MARK: - Offline

/// What a thumbnail load depends on: the result, and whether the server can answer.
struct ThumbnailLoad: Hashable {
    let id: String
    let connected: Bool
}

/// Why the server can't be reached, and one tap to try again (design spec 6.8). The gallery
/// stays below it, so what you made is still there to look at.
struct OfflineNotice: View {
    @Bindable var model: StudioModel

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            Image(systemName: model.denied ? "lock.slash" : "wifi.slash")
                .font(.subheadline.weight(.medium))
                .foregroundStyle(Palette.fault)
                .padding(.top, 2)
            VStack(alignment: .leading, spacing: 3) {
                Text(model.denied ? "Access needs your attention" : "Can't reach \(model.serverName)")
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(Palette.warnInk)
                Text(model.errorText ?? "Check that the server is running and this iPhone is on Tailscale.")
                    .font(.footnote)
                    .foregroundStyle(Palette.warnInk.opacity(0.85))
                    .lineLimit(4)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 8)
            Button {
                Task { await model.connect() }
            } label: {
                Text("Retry")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(Palette.text1)
                    .frame(minWidth: 44, minHeight: 32)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
        }
        .padding(.vertical, 10)
        .padding(.leading, 14)
        .padding(.trailing, 10)
        .background(Palette.warnWash, in: .rect(cornerRadius: 12, style: .continuous))
        .overlay(alignment: .leading) {
            Rectangle().fill(Palette.fault).frame(width: 3)
        }
        .clipShape(.rect(cornerRadius: 12, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .strokeBorder(Palette.warnLine, lineWidth: 0.5)
        }
        .accessibilityElement(children: .contain)
    }
}

// MARK: - Status row

/// What Studio is doing, in one line above the stage, with the queue one tap away.
struct StageHeader: View {
    @Bindable var model: StudioModel
    var imageCount: Int
    @State private var showsQueue = false

    var body: some View {
        HStack(spacing: 8) {
            status
            Spacer(minLength: 8)
            if !model.queue.queuePending.isEmpty {
                queueButton
                    .transition(.opacity)
            } else if imageCount > 0 {
                Text("\(imageCount) image\(imageCount == 1 ? "" : "s")")
                    .font(.footnote.monospacedDigit())
                    .foregroundStyle(Palette.text3)
            }
        }
        .frame(minHeight: 32)
        .animation(Motion.snappy, value: model.queue.queuePending.isEmpty)
    }

    @ViewBuilder
    private var status: some View {
        HStack(spacing: 6) {
            switch statusKind {
            case .offline(let connecting):
                Image(systemName: connecting ? "arrow.triangle.2.circlepath" : "wifi.slash")
                    .foregroundStyle(connecting ? Palette.warn : Palette.fault)
                Text(connecting ? "Connecting" : "Not connected").foregroundStyle(Palette.text2)
            case .running:
                LiveDot(color: Palette.accentSoft)
                Text(runningText).foregroundStyle(Palette.text1).monospacedDigit()
            case .queued:
                Image(systemName: "clock").foregroundStyle(Palette.text3)
                Text("Queued").foregroundStyle(Palette.text2)
            case .done:
                Image(systemName: "checkmark.circle.fill").foregroundStyle(Palette.ok)
                Text("Done").foregroundStyle(Palette.text2)
            case .failed:
                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(Palette.fault)
                Text(model.errorText ?? "Run failed").foregroundStyle(Palette.fault).lineLimit(2)
            case .stopped:
                Image(systemName: "stop.circle").foregroundStyle(Palette.text3)
                Text("Stopped").foregroundStyle(Palette.text2)
            case .ready:
                Text("Ready").foregroundStyle(Palette.text3)
            }
            if model.auto {
                Text("Auto")
                    .font(.caption.weight(.medium))
                    .foregroundStyle(Palette.accentText)
                    .padding(.horizontal, 7)
                    .frame(height: 20)
                    .background(Palette.accentWash, in: .rect(cornerRadius: 6, style: .continuous))
            }
        }
        .font(.footnote.weight(.medium))
        .accessibilityElement(children: .combine)
    }

    private enum StatusKind { case offline(Bool), running, queued, done, failed, stopped, ready }

    private var statusKind: StatusKind {
        if model.connection != .connected { return .offline(model.connection == .connecting) }
        switch model.runState {
        case .running: return .running
        case .queued: return model.isRunning ? .queued : .ready
        case .done: return model.isRunning ? .running : .done
        case .failed: return .failed
        case .stopped: return model.isRunning ? .running : .stopped
        case .idle: return model.isRunning ? .running : .ready
        }
    }

    private var runningText: String {
        model.progressMax > 0
            ? "Generating \(Int(model.progressValue)) / \(Int(model.progressMax))"
            : "Generating"
    }

    private var queueButton: some View {
        Button {
            showsQueue = true
        } label: {
            HStack(spacing: 5) {
                Image(systemName: "list.bullet")
                Text("\(model.queue.queuePending.count) waiting").monospacedDigit()
            }
            .font(.footnote.weight(.medium))
            .foregroundStyle(Palette.text2)
            .padding(.horizontal, 10)
            .frame(height: 30)
            .background(Palette.fill2, in: .capsule)
            .contentShape(.capsule)
        }
        .buttonStyle(.plain)
        .popover(isPresented: $showsQueue) {
            QueuePopover(model: model)
                .presentationCompactAdaptation(.popover)
        }
    }
}

/// The running run and everything waiting, each cancellable, and one way to clear it all.
private struct QueuePopover: View {
    @Bindable var model: StudioModel
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(text: "Queue", count: "\(model.queueEntries.count)")
            ScrollView {
                QueueCard(model: model)
            }
            .frame(maxHeight: 320)
            .fixedSize(horizontal: false, vertical: true)
            Button(role: .destructive) {
                Task {
                    await model.stopAll()
                    dismiss()
                }
            } label: {
                Text("Stop and clear queue")
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(Palette.fault)
                    .frame(maxWidth: .infinity, minHeight: 40)
                    .background(Palette.faultWash, in: .rect(cornerRadius: 10, style: .continuous))
            }
            .buttonStyle(.plain)
        }
        .padding(14)
        .frame(width: 300)
        .presentationBackground(Palette.overlay)
        .onChange(of: model.queueEntries.isEmpty) { _, empty in
            if empty { dismiss() }
        }
    }
}

// MARK: - Hero

/// The live run resolving under a thin progress line with a tabular step count, or the
/// newest image when nothing runs. The desktop's live tile, at phone scale.
struct HeroTile: View {
    @Bindable var model: StudioModel
    var zoom: Namespace.ID
    /// Set when the hero shows the newest finished image, which is the viewer's zoom source.
    var newestId: String?
    var onOpen: () -> Void

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(Palette.well)
            if let image = model.latestImage {
                Image(uiImage: image)
                    .resizable()
                    .aspectRatio(contentMode: .fit)
                    .opacity(waitingForPreview ? 0.35 : 1)
                    .animation(Motion.easeOut, value: image)
                if waitingForPreview {
                    Text(model.runState == .queued && model.progressMax == 0 ? "Queued" : "Generating")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(Palette.glassInk)
                        .shadow(color: .black.opacity(0.5), radius: 6)
                }
            } else if model.isRunning {
                Text("Generating")
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(Palette.text2)
                    .opacity(reduceMotion ? 1 : 0.85)
            } else {
                placeholder
            }
        }
        .clipShape(.rect(cornerRadius: 16, style: .continuous))
        .overlay(alignment: .topLeading) {
            if model.isRunning {
                LiveBadge(model: model)
                    .padding(10)
                    .transition(.opacity)
            }
        }
        .overlay(alignment: .bottom) {
            if model.isRunning {
                progressLine
            }
        }
        .modifier(ZoomSource(id: newestId, zoom: zoom))
        .contentShape(.rect(cornerRadius: 16, style: .continuous))
        .onTapGesture { onOpen() }
        .animation(Motion.smooth, value: model.isRunning)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isButton)
        .accessibilityLabel(model.isRunning ? "Live preview" : "Newest image")
        .accessibilityHint("Opens the newest image full screen")
    }

    /// A run started but no preview frame came yet: the last image stays, dimmed.
    private var waitingForPreview: Bool { model.isRunning && model.frames.isEmpty }

    private var progressLine: some View {
        GeometryReader { proxy in
            ZStack(alignment: .leading) {
                Rectangle().fill(.black.opacity(0.4))
                Rectangle()
                    .fill(Palette.accent)
                    .frame(width: proxy.size.width * min(max(model.progress, 0), 1))
                    .animation(Motion.linear, value: model.progress)
            }
        }
        .frame(height: 3)
        .clipShape(.rect(bottomLeadingRadius: 16, bottomTrailingRadius: 16, style: .continuous))
        .allowsHitTesting(false)
    }

    /// The frame waiting for the first image, at the size the workflow will produce.
    private var placeholder: some View {
        VStack(spacing: 8) {
            StudioMark()
                .frame(width: 36, height: 36)
                .opacity(0.9)
            Text(placeholderTitle)
                .font(.headline)
                .foregroundStyle(Palette.text1)
            Text(subtitle)
                .font(.footnote.monospacedDigit())
                .foregroundStyle(Palette.text3)
                .multilineTextAlignment(.center)
        }
        .padding(20)
    }

    private var placeholderTitle: String {
        switch model.connection {
        case .connected: "Describe an image to start"
        case .connecting: "Connecting to \(model.serverName)"
        case .offline: "Not connected"
        }
    }

    private var subtitle: String {
        if let size = model.targetSize {
            return "Your next image, \(Int(size.width)) × \(Int(size.height)), appears here."
        }
        return "Your next image appears here."
    }
}

/// Glass step count on the live hero: a pulsing dot and "16 / 28" in tabular figures.
private struct LiveBadge: View {
    @Bindable var model: StudioModel

    var body: some View {
        HStack(spacing: 6) {
            LiveDot(color: Color(uiColor: UIColor(hex: "#93A5FF")!))
            Text(text)
                .font(.caption.weight(.semibold).monospacedDigit())
                .foregroundStyle(Palette.glassInk)
                .contentTransition(.numericText())
        }
        .padding(.horizontal, 9)
        .frame(height: 24)
        .background(Palette.glass, in: .capsule)
    }

    private var text: String {
        if model.progressMax > 0 { return "\(Int(model.progressValue)) / \(Int(model.progressMax))" }
        return model.runState == .running ? "Starting" : "Queued"
    }
}

/// The live dot. It pulses unless Reduce Motion is on.
struct LiveDot: View {
    var color: Color
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var dim = false

    var body: some View {
        Circle()
            .fill(color)
            .frame(width: 6, height: 6)
            .opacity(dim ? 0.45 : 1)
            .onAppear {
                guard !reduceMotion else { return }
                withAnimation(.easeInOut(duration: 0.8).repeatForever(autoreverses: true)) { dim = true }
            }
    }
}

// MARK: - Tiles

/// A square thumbnail of one result. New images slide in at the front, so the grid never
/// reshuffles while Auto or a batch is running.
struct GalleryTile: View {
    @Bindable var model: StudioModel
    let result: ResultItem
    var zoom: Namespace.ID
    @State private var image: UIImage?
    @State private var photoSave = PhotoSave()
    @State private var confirmingDelete = false
    @State private var reused = 0

    var body: some View {
        Color.clear
            .overlay {
                if let image {
                    Image(uiImage: image)
                        .resizable()
                        .aspectRatio(contentMode: .fill)
                        .transition(.opacity)
                } else {
                    Palette.well
                }
            }
            .clipShape(.rect(cornerRadius: 12, style: .continuous))
            .contentShape(.rect(cornerRadius: 12, style: .continuous))
            .matchedTransitionSource(id: result.id, in: zoom)
            .animation(.easeOut(duration: Motion.ui), value: image != nil)
            .task(id: ThumbnailLoad(id: result.id, connected: model.connection == .connected)) {
                // Kept results can outlive a connection; one that failed offline loads on reconnect.
                if image == nil { image = await model.thumbnail(for: result, maxPixel: 320) }
            }
            .accessibilityElement()
            .accessibilityLabel(result.title)
            .accessibilityAddTraits(.isButton)
            .accessibilityHint("Opens the image")
            .contextMenu { menu }
            .photoSave(photoSave)
            .confirmDelete(isPresented: $confirmingDelete) { try? await model.delete(result) }
            .sensoryFeedback(.selection, trigger: reused)
    }

    /// The viewer's actions, one touch and hold away, without leaving the stage.
    @ViewBuilder
    private var menu: some View {
        if model.promptText(of: result) != nil {
            Button {
                if model.reusePrompt(of: result) { reused += 1 }
            } label: {
                Label("Use this prompt", systemImage: "text.insert")
            }
        }
        if model.canReuseSettings(of: result) {
            Button {
                if model.reuseSettings(of: result) { reused += 1 }
            } label: {
                Label("Reuse run settings", systemImage: "slider.horizontal.3")
            }
        }
        Button {
            Task {
                if let data = await model.originalData(for: result) { await photoSave.save(data) }
            }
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
                confirmingDelete = true
            } label: {
                Label("Delete", systemImage: "trash")
            }
        }
    }
}

private struct ZoomSource: ViewModifier {
    let id: String?
    var zoom: Namespace.ID

    func body(content: Content) -> some View {
        if let id {
            content.matchedTransitionSource(id: id, in: zoom)
        } else {
            content
        }
    }
}

extension StudioModel {
    /// The workflow's own width and height inputs, so the empty hero matches the image to come.
    var targetSize: (width: Double, height: Double)? {
        guard let width = controls.first(where: { $0.key == "width" })?.value.numberValue,
              let height = controls.first(where: { $0.key == "height" })?.value.numberValue,
              width > 0, height > 0 else { return nil }
        return (width, height)
    }
}
