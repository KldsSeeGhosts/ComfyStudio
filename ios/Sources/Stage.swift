import SwiftUI

// MARK: - Stage (desktop `stage.rs`, the Create page rework)

/// The picture side of Create: the current take large (the live run, the newest image, or a
/// take picked from History) and nothing else, so the artwork is the focal point. Recent
/// takes, compare and reuse live in the History sheet the header opens. Nothing here scrolls,
/// so the header above stays put and the take never slides under it.
struct StageView: View {
    @Bindable var model: StudioModel
    var zoom: Namespace.ID
    var narrow: Bool
    /// The header's History button presents the recent takes here.
    var showsHistory: Binding<Bool> = .constant(false)
    var onOpenNewest: () -> Void
    var onOpen: (String) -> Void
    var onOpenGallery: () -> Void = {}

    /// A take picked from the strip. Cleared when a new take lands or a run starts.
    @State private var pickedId: String?
    @State private var pickedImage: UIImage?
    @State private var comparing: ComparePair?
    @State private var picks = 0

    private var strip: [ResultItem] { CreateStage.strip(model.results, limit: CreateStage.stripLimit) }

    private var picked: ResultItem? {
        CreateStage.picked(pickedId, in: model.results).flatMap { id in model.results.first { $0.id == id } }
    }

    /// What the hero names under the take: the picked take, else the newest when nothing runs.
    private var shownTake: ResultItem? {
        if let picked { return picked }
        guard !model.isRunning, model.latestImage != nil else { return nil }
        return model.results.first { $0.media == "image" }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: narrow ? 10 : 14) {
            if model.connection == .offline {
                OfflineNotice(model: model)
                    .transition(.opacity)
            }
            GeometryReader { proxy in
                let size = CreateStage.heroSize(aspect: heroAspect, in: proxy.size)
                hero
                    .frame(width: size.width, height: size.height)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: narrow ? .center : .top)
            }
            .frame(minHeight: 160)
        }
        .padding(.horizontal, narrow ? 12 : 16)
        .padding(.top, 2)
        .padding(.bottom, narrow ? 6 : 12)
        .animation(Motion.snappy, value: model.connection == .offline)
        .sensoryFeedback(.selection, trigger: picks)
        .task(id: pickedId) { await loadPicked() }
        // A new take or a new run takes the hero back.
        .onChange(of: model.results.first?.id) { _, _ in pickedId = nil }
        .onChange(of: model.isRunning) { _, running in if running { pickedId = nil } }
        .sheet(isPresented: showsHistory) {
            HistorySheet(
                model: model, items: strip, zoom: zoom, selectedId: shownTake?.id,
                onPick: { id in
                    pick(id)
                    showsHistory.wrappedValue = false
                },
                onCompare: { result in
                    compareTarget(result).map { compare in { showsHistory.wrappedValue = false; compare() } }
                },
                onOpenGallery: {
                    showsHistory.wrappedValue = false
                    onOpenGallery()
                }
            )
            .presentationDetents([.medium, .large])
            .presentationDragIndicator(.visible)
            .presentationBackground(Palette.ground)
        }
        .sheet(item: $comparing) { pair in
            NavigationStack {
                CompareView(model: model, first: pair.first, second: pair.second)
                    .toolbar {
                        ToolbarItem(placement: .cancellationAction) {
                            Button("Done") { comparing = nil }
                        }
                    }
            }
            .presentationBackground(Palette.ground)
        }
        // VoiceOver announces finish, failure and offline only, not every step.
        .onChange(of: model.runState) { _, state in
            switch state {
            case .done: AccessibilityNotification.Announcement("Run finished").post()
            case .failed: AccessibilityNotification.Announcement("Run failed").post()
            default: break
            }
        }
        .onChange(of: model.connection) { _, connection in
            if connection == .offline {
                AccessibilityNotification.Announcement("Offline. Pictures load when ComfyUI is back.").post()
            }
        }
    }

    private var hero: some View {
        HeroTile(
            model: model, zoom: zoom,
            newestId: picked == nil && !model.isRunning && model.latestImage != nil ? shownTake?.id : nil,
            picked: picked.map { PickedTake(result: $0, image: pickedImage) },
            caption: shownTake.map { CreateStage.caption(for: $0) },
            onOpen: {
                if let picked { onOpen(picked.id) } else { onOpenNewest() }
            },
            onBackToNewest: { pick(nil) }
        )
    }

    private func pick(_ id: String?) {
        let newest = model.results.first { $0.media == "image" }?.id
        // Picking the newest while nothing runs is the same as no pick.
        let next = (id == newest && !model.isRunning) ? nil : id
        guard next != pickedId else { return }
        withAnimation(Motion.snappy) { pickedId = next }
        picks += 1
    }

    /// Compare the take in the hero with another from the strip, when the hero shows a take.
    private func compareTarget(_ result: ResultItem) -> (() -> Void)? {
        guard let shown = shownTake, shown.id != result.id else { return nil }
        return { comparing = ComparePair(first: shown, second: result) }
    }

    private func loadPicked() async {
        pickedImage = nil
        guard let picked else { return }
        let image = await model.thumbnail(for: picked, maxPixel: 1600)
        guard !Task.isCancelled else { return }
        withAnimation(.easeOut(duration: Motion.ui)) { pickedImage = image }
    }

    /// Width over height of what the hero shows: the picked or newest image, else the
    /// workflow's own size.
    private var heroAspect: CGFloat {
        if picked != nil, let image = pickedImage, image.size.height > 0 {
            return image.size.width / image.size.height
        }
        if picked == nil, let image = model.latestImage, image.size.height > 0 {
            return image.size.width / image.size.height
        }
        if let size = model.targetSize { return size.width / size.height }
        return 1
    }
}

/// Two takes to compare, A and B.
struct ComparePair: Identifiable {
    let first: ResultItem
    let second: ResultItem
    var id: String { first.id + "|" + second.id }
}

/// A take picked from the strip, with its image once loaded.
struct PickedTake {
    let result: ResultItem
    let image: UIImage?
}

/// Create page maths, from the results and the space alone.
enum CreateStage {
    static let stripLimit = 24

    /// The newest images, at most `limit`.
    static func strip(_ results: [ResultItem], limit: Int) -> [ResultItem] {
        Array(results.lazy.filter { $0.media == "image" }.prefix(limit))
    }

    /// The picked take while it still exists; a deleted or removed take drops the pick.
    static func picked(_ id: String?, in results: [ResultItem]) -> String? {
        guard let id, results.contains(where: { $0.id == id && $0.media == "image" }) else { return nil }
        return id
    }

    /// The largest size of the given aspect inside `space`, never below 120 pt on a side.
    static func heroSize(aspect: CGFloat, in space: CGSize) -> CGSize {
        let aspect = min(max(aspect, 0.25), 4)
        guard space.width > 0, space.height > 0 else { return CGSize(width: 120, height: 120) }
        var width = space.width
        var height = width / aspect
        if height > space.height {
            height = space.height
            width = height * aspect
        }
        return CGSize(width: max(width.rounded(.down), 120), height: max(height.rounded(.down), 120))
    }

    /// The line under a take: its workflow and when it was made.
    static func caption(for result: ResultItem, now: Date = Date(), calendar: Calendar = .current) -> String {
        let workflow = GalleryQuery.label(for: result.workflow)
        guard result.created.timeIntervalSince1970 > 946_684_800 else { return workflow }
        let time = calendar.isDate(result.created, inSameDayAs: now)
            ? result.created.formatted(date: .omitted, time: .shortened)
            : result.created.formatted(.dateTime.month(.abbreviated).day())
        return "\(workflow), \(time)"
    }
}

/// Recent takes in a grid, away from the Create canvas: a tap shows one large on Create,
/// touch and hold for compare, reuse, Vary, share and delete. Ends with a way into the Gallery.
struct HistorySheet: View {
    @Bindable var model: StudioModel
    let items: [ResultItem]
    var zoom: Namespace.ID
    let selectedId: String?
    var onPick: (String?) -> Void
    var onCompare: (ResultItem) -> (() -> Void)?
    var onOpenGallery: () -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 96), spacing: 6)], spacing: 6) {
                    ForEach(items) { result in
                        let selected = result.id == selectedId
                        GalleryTile(model: model, result: result, zoom: zoom, maxPixel: 240,
                                    cornerRadius: 10, onCompare: onCompare(result))
                            .overlay {
                                RoundedRectangle(cornerRadius: 10, style: .continuous)
                                    .strokeBorder(Palette.accentText, lineWidth: selected ? 2 : 0)
                            }
                            .onTapGesture { onPick(result.id) }
                            .accessibilityAddTraits(selected ? [.isSelected] : [])
                            .accessibilityHint("Shows this take large on Create. Touch and hold for compare and reuse.")
                    }
                }
                .padding(16)
                Text("Touch and hold a take to compare it with the one on Create, reuse its prompt or settings, or Vary it.")
                    .font(.studio(.footnote))
                    .foregroundStyle(Palette.text3)
                    .padding(.horizontal, 20)
                    .padding(.bottom, 20)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .navigationTitle("History")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    Button("Gallery", action: onOpenGallery)
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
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
                .font(.studio(.subheadline, strong: true))
                .foregroundStyle(Palette.fault)
                .padding(.top, 2)
            VStack(alignment: .leading, spacing: 3) {
                Text(model.denied ? "Access needs your attention" : "Can't reach \(model.serverName)")
                    .font(.studio(.subheadline, strong: true))
                    .foregroundStyle(Palette.warnInk)
                Text(model.errorText ?? "Check that the server is running and this iPhone is on Tailscale.")
                    .font(.studio(.footnote))
                    .foregroundStyle(Palette.warnInk.opacity(0.85))
                    .lineLimit(4)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 8)
            Button {
                Task { await model.connect() }
            } label: {
                Text("Connect")
                    .font(.studio(.subheadline, strong: true))
                    .foregroundStyle(Palette.onAccent)
                    .padding(.horizontal, 16)
                    .frame(minWidth: 44, minHeight: 44)
                    .background(Palette.accent, in: .capsule)
                    .contentShape(.capsule)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Connect")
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
    /// In the header under the workflow name: one short line, the queue chip slimmer.
    var compact = false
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
                    .font(.studio(.footnote).monospacedDigit())
                    .foregroundStyle(Palette.text3)
            }
        }
        .frame(minHeight: compact ? 24 : 32)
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
                    .font(.studio(.caption, strong: true))
                    .foregroundStyle(Palette.accentText)
                    .padding(.horizontal, 7)
                    .frame(height: 20)
                    .background(Palette.accentWash, in: .rect(cornerRadius: 6, style: .continuous))
            }
        }
        .font(.studio(.footnote, strong: true))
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
            .font(.studio(.footnote, strong: true))
            .foregroundStyle(Palette.text2)
            .padding(.horizontal, 10)
            .frame(height: compact ? 26 : 32)
            .background(Palette.fill2, in: .capsule)
            .frame(minHeight: compact ? 24 : 44)
            .contentShape(.rect)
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
                    .font(.studio(.subheadline, strong: true))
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

// MARK: - Stage state (brief 6.1, iOS words in 9.5)

/// What the hero (and a viewer page) shows. One pure mapping from run, connection and
/// asset facts, so offline never reads as loading and a missing file never spins forever.
enum StageState: Equatable {
    case ready
    case developing
    case starting
    case queued
    case previewsOff
    case loading
    case offline
    case connecting
    case failed(String)
    case missing
    case runFailed(String?)
    case empty

    static func evaluate(
        connection: StudioModel.Connection,
        isRunning: Bool,
        runState: StudioModel.RunState,
        hasFrame: Bool,
        livePreviewsOn: Bool,
        hasImage: Bool,
        failure: StudioModel.AssetFailure?,
        runFailureReason: String?,
        hasResult: Bool
    ) -> StageState {
        if connection == .connecting, !hasImage { return .connecting }
        if isRunning {
            if runState == .queued, !hasFrame { return .queued }
            if hasFrame { return .developing }
            if !livePreviewsOn { return .previewsOff }
            return .starting
        }
        if runState == .failed { return .runFailed(runFailureReason) }
        if !hasResult { return .empty }
        // A picture already in memory shows even offline or after a later fetch failure.
        if hasImage { return .ready }
        if connection == .offline { return .offline }
        if let failure {
            switch failure {
            case .missing: return .missing
            case .failed(let reason): return .failed(reason)
            }
        }
        return .loading
    }
}

// MARK: - Hero

/// The live run resolving under a thin progress line with a tabular step count, or the
/// newest image when nothing runs. The desktop's live tile, at phone scale. Every stage
/// state (offline, loading, missing, failed, previews off) is drawn here instead of a
/// spinner that never resolves; tapping the hero opens the viewer whenever there is a
/// take or a run, finished or not.
struct HeroTile: View {
    @Bindable var model: StudioModel
    var zoom: Namespace.ID
    /// Set when the hero shows the newest finished image, which is the viewer's zoom source.
    var newestId: String?
    /// A take picked from the strip, shown instead of the newest or the live run.
    var picked: PickedTake?
    /// The shown take's workflow and time, on a glass plate at the bottom.
    var caption: String?
    var onOpen: () -> Void
    var onBackToNewest: () -> Void = {}

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(Palette.well)
            if let look = ditherLook {
                DitherField(look: look, clearing: ditherClearing)
                    .transition(.opacity)
            }
            if let picked {
                if let image = picked.image {
                    Image(uiImage: image)
                        .resizable()
                        .aspectRatio(contentMode: .fit)
                        .transition(.opacity)
                } else {
                    DitherField(look: .loading)
                }
            } else {
            switch state {
            case .empty:
                placeholder
            case .connecting:
                VStack(spacing: 10) {
                    ProgressView().tint(Palette.text3)
                    Text("Connecting to \(model.serverName)")
                        .font(.studio(.headline)).foregroundStyle(Palette.text1)
                }
                .padding(20)
            case .loading:
                VStack(spacing: 10) {
                    Image(systemName: "photo").font(.title3).foregroundStyle(Palette.text3)
                    Text("Loading picture").font(.studio(.headline)).foregroundStyle(Palette.text1)
                }
                .padding(20)
            case .offline:
                statePlate(icon: "server.rack", title: "Offline",
                           sub: "This picture loads when ComfyUI is back.") {
                    Button("Connect") { Task { await model.connect() } }
                        .buttonStyle(HeroPlateButtonStyle())
                }
            case .failed(let reason):
                statePlate(icon: "exclamationmark.triangle", title: "Couldn't load this picture",
                           sub: reason) {
                    Button("Try again") { retryNewest() }
                        .buttonStyle(HeroPlateButtonStyle())
                }
            case .missing:
                statePlate(icon: "exclamationmark.triangle", title: "File missing on the server",
                           sub: nil) {
                    Button("Remove from history") { removeNewest() }
                        .buttonStyle(HeroPlateButtonStyle())
                }
            case .ready, .developing:
                if let image = model.latestImage {
                    Image(uiImage: image)
                        .resizable()
                        .aspectRatio(contentMode: .fit)
                        .animation(reduceMotion ? nil : Motion.easeOut, value: image)
                }
            case .starting, .queued, .previewsOff:
                // No step frame yet: the last finished picture stays up with nothing over
                // it until the new one replaces it. The progress line is the only cue.
                if let image = model.latestImage {
                    Image(uiImage: image)
                        .resizable()
                        .aspectRatio(contentMode: .fit)
                        .animation(reduceMotion ? nil : Motion.easeOut, value: image)
                }
            case .runFailed:
                if let image = model.latestImage {
                    Image(uiImage: image)
                        .resizable()
                        .aspectRatio(contentMode: .fit)
                        .opacity(0.35)
                        .animation(reduceMotion ? nil : Motion.easeOut, value: image)
                }
                dimmedPlate
            }
            }
        }
        .clipShape(.rect(cornerRadius: 16, style: .continuous))
        .overlay(alignment: .bottomLeading) {
            if let caption, !model.isRunning || picked != nil {
                Text(caption)
                    .font(.studio(.caption, strong: true))
                    .foregroundStyle(Palette.glassInk)
                    .lineLimit(1)
                    // A label on the picture: it grows a little, never over the take.
                    .dynamicTypeSize(...DynamicTypeSize.xLarge)
                    .padding(.horizontal, 9)
                    .frame(height: 24)
                    .background(Palette.glass, in: .capsule)
                    .padding(10)
                    .transition(.opacity)
                    .accessibilityHidden(true)
            }
        }
        .overlay(alignment: .topTrailing) {
            if picked != nil {
                Button(action: onBackToNewest) {
                    HStack(spacing: 5) {
                        if model.isRunning { LiveDot(color: Palette.mediaLive) }
                        Text(model.isRunning ? "Live" : "Newest")
                    }
                    .dynamicTypeSize(...DynamicTypeSize.xLarge)
                    .font(.studio(.caption, strong: true))
                    .foregroundStyle(Palette.glassInk)
                    .padding(.horizontal, 10)
                    .frame(height: 28)
                    .background(Palette.glass, in: .capsule)
                    .padding(8)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .transition(.opacity)
                .accessibilityLabel(model.isRunning ? "Show the live run" : "Show the newest take")
            }
        }
        .overlay(alignment: .topLeading) {
            if picked == nil, state == .developing {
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
        .modifier(ZoomSource(id: picked?.result.id ?? newestId, zoom: zoom))
        .animation(Motion.snappy, value: picked?.result.id)
        .contentShape(.rect(cornerRadius: 16, style: .continuous))
        .onTapGesture { if canOpen { onOpen() } }
        .animation(Motion.smooth, value: model.isRunning)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(canOpen ? .isButton : [])
        .accessibilityLabel(accessibilityText)
        .accessibilityHint(canOpen ? accessibilityHint : "")
    }

    private var newestResult: ResultItem? { model.results.first { $0.media == "image" } }

    /// Text over the dither gets a soft clearing; a run with no preview has no text.
    private var ditherClearing: CGSize {
        switch state {
        case .starting, .queued, .previewsOff: return .zero
        default: return CGSize(width: 150, height: 56)
        }
    }

    /// The dither behind the hero: a band while it waits, a sweep while a picture loads,
    /// a still pool offline, and a field that fills in with the steps while a run has no
    /// preview yet.
    private var ditherLook: DitherField.Look? {
        if picked != nil { return nil }
        switch state {
        case .empty: return .band
        case .connecting, .loading: return .loading
        case .offline: return .still
        case .starting, .queued, .previewsOff:
            guard model.latestImage == nil else { return nil }
            let max = model.progressMax
            return .developing(max > 0 ? model.progressValue / max : 0)
        default: return nil
        }
    }

    private var state: StageState {
        StageState.evaluate(
            connection: model.connection,
            isRunning: model.isRunning,
            runState: model.runState,
            hasFrame: !model.frames.isEmpty,
            livePreviewsOn: model.settings.livePreview,
            hasImage: model.latestImage != nil,
            failure: newestResult.flatMap { model.assetFailure(for: $0.id) },
            runFailureReason: model.errorText,
            hasResult: newestResult != nil
        )
    }

    /// The viewer opens whenever there is a take or a run, finished, loading or live.
    private var canOpen: Bool { picked != nil || newestResult != nil || model.isRunning }

    private var stepText: String {
        model.progressMax > 0 ? "Step \(Int(model.progressValue)) / \(Int(model.progressMax))" : "Starting"
    }

    /// Text over a dimmed picture sits on a glass plate so it reads in both themes.
    private func statePlate<Content: View>(icon: String, title: String, sub: String?,
                                           @ViewBuilder action: () -> Content) -> some View {
        VStack(spacing: 8) {
            Image(systemName: icon).font(.studio(.headline)).foregroundStyle(Palette.text3)
            Text(title).font(.studio(.headline)).foregroundStyle(Palette.text1)
                .multilineTextAlignment(.center)
            if let sub {
                Text(sub).font(.studio(.footnote)).foregroundStyle(Palette.text3)
                    .multilineTextAlignment(.center).lineLimit(3)
            }
            action()
        }
        .padding(20)
    }

    @ViewBuilder
    private var dimmedPlate: some View {
        VStack(spacing: 8) {
            switch state {
            case .runFailed(let reason):
                Image(systemName: "exclamationmark.triangle")
                    .font(.studio(.headline)).foregroundStyle(Palette.glassMuted)
                Text("Run failed").font(.studio(.headline)).foregroundStyle(Palette.glassInk)
                if let reason {
                    Text(reason).font(.studio(.footnote)).foregroundStyle(Palette.glassMuted)
                        .multilineTextAlignment(.center).lineLimit(3)
                }
                Button("Try again") {
                    guard model.canGenerate else { return }
                    Task { await model.generate() }
                }
                .buttonStyle(HeroPlateButtonStyle())
                .disabled(!model.canGenerate)
            default:
                EmptyView()
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .background(Palette.glass, in: .rect(cornerRadius: 12, style: .continuous))
        .padding(20)
    }

    private func retryNewest() {
        guard let newestResult else { return }
        model.clearAssetFailure(for: newestResult.id)
        Task { await model.reloadNewestImage() }
    }

    private func removeNewest() {
        guard let newestResult else { return }
        model.removeFromHistory(newestResult.id)
    }

    private var accessibilityText: String {
        if let picked { return "Picked take, \(picked.result.title)" }
        switch state {
        case .ready:
            return "Newest image, \(newestResult?.title ?? "")"
        case .developing:
            return model.progressMax > 0
                ? "Live preview, step \(Int(model.progressValue)) of \(Int(model.progressMax))"
                : "Live preview"
        case .starting:
            return "Generating, \(stepText.lowercased())"
        case .queued:
            return "Queued"
        case .previewsOff:
            return "Generating, step previews are off"
        case .loading:
            return "Loading picture"
        case .offline:
            return "\(newestResult?.title ?? "Picture"), offline, loads when ComfyUI is back"
        case .connecting:
            return "Connecting to \(model.serverName)"
        case .failed(let reason):
            return "Couldn't load this picture, \(reason)"
        case .missing:
            return "File missing on the server"
        case .runFailed(let reason):
            return "Run failed" + (reason.map { ", \($0)" } ?? "")
        case .empty:
            return placeholderTitle
        }
    }

    private var accessibilityHint: String {
        switch state {
        case .developing, .starting, .queued, .previewsOff:
            return "Opens the live run full screen"
        case .loading, .ready:
            return "Opens the newest image full screen"
        default:
            return "Opens the viewer"
        }
    }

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
                .frame(width: 44, height: 44)
            Text(placeholderTitle)
                .font(.displayM)
                .multilineTextAlignment(.center)
                .foregroundStyle(Palette.text1)
            Text(subtitle)
                .font(.studio(.footnote).monospacedDigit())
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

/// Pill action on a hero state plate: dark label on a white pill, 44 pt tall in both themes.
private struct HeroPlateButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.studio(.footnote, strong: true))
            .foregroundStyle(Palette.mediaButtonInk)
            .padding(.horizontal, 14)
            .frame(minHeight: 44)
            .background(Palette.glassInk, in: .capsule)
            .contentShape(.capsule)
            .opacity(configuration.isPressed ? 0.8 : 1)
    }
}

/// Glass step count on the live hero: a pulsing dot and "16 / 28" in tabular figures.
struct LiveBadge: View {
    @Bindable var model: StudioModel

    var body: some View {
        HStack(spacing: 6) {
            LiveDot(color: Palette.mediaLive)
            Text(text)
                .font(.studio(.caption, strong: true).monospacedDigit())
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

/// Size the well and its hit target to the whole thumbnail, including in the history sheet.
struct GalleryTile: View {
    @Bindable var model: StudioModel
    let result: ResultItem
    var zoom: Namespace.ID
    var maxPixel: CGFloat = 320
    var cornerRadius: CGFloat = 12
    /// Compares this take with the one shown large, when there is one.
    var onCompare: (() -> Void)?
    @State private var image: UIImage?
    @State private var photoSave = PhotoSave()
    @State private var confirmingDelete = false
    @State private var reused = 0
    @State private var favorited = 0

    private var aspect: CGFloat {
        guard let size = image?.size, size.width > 0, size.height > 0 else { return 2.0 / 3.0 }
        return size.width / size.height
    }

    var body: some View {
        Palette.well
            .aspectRatio(aspect, contentMode: .fit)
            .overlay {
                if let image {
                    Image(uiImage: image)
                        .resizable()
                        .scaledToFit()
                        .transition(.opacity)
                } else if let failure = model.assetFailure(for: result.id), model.connection == .connected {
                    Palette.well
                        .overlay {
                            VStack(spacing: 4) {
                                Image(systemName: failure == .missing ? "photo.badge.exclamationmark" : "photo.slash")
                                    .font(.studio(.subheadline)).foregroundStyle(Palette.text3)
                                Text(failure == .missing ? "Missing" : "Couldn't load")
                                    .font(.studio(.caption2)).foregroundStyle(Palette.text3)
                                    .lineLimit(1)
                            }
                        }
                } else {
                    Palette.well
                }
            }
            .overlay(alignment: .bottomTrailing) {
                if model.isFavorite(result) {
                    Image(systemName: "heart.fill")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(Palette.mediaFavorite)
                        .padding(5)
                        .background(Palette.glass, in: .circle)
                        .padding(5)
                        .transition(.scale.combined(with: .opacity))
                        .accessibilityHidden(true)
                }
            }
            .clipShape(.rect(cornerRadius: cornerRadius, style: .continuous))
            .contentShape(.rect(cornerRadius: cornerRadius, style: .continuous))
            .contentShape(.contextMenuPreview, .rect(cornerRadius: cornerRadius, style: .continuous))
            .matchedTransitionSource(id: result.id, in: zoom)
            .animation(.easeOut(duration: Motion.ui), value: image != nil)
            .task(id: ThumbnailLoad(id: "\(result.id)#\(model.retryToken(for: result.id))", connected: model.connection == .connected)) {
                // Kept results can outlive a connection; one that failed offline loads on reconnect.
                if image == nil { image = await model.thumbnail(for: result, maxPixel: maxPixel) }
            }
            .accessibilityElement()
            .accessibilityLabel(result.title)
            .accessibilityValue(model.isFavorite(result) ? "Favorite" : "")
            .accessibilityAddTraits(.isButton)
            .accessibilityHint("Opens the image")
            .contextMenu { menu }
            .photoSave(photoSave)
            .confirmDelete(isPresented: $confirmingDelete) { try? await model.delete(result) }
            .sensoryFeedback(.selection, trigger: reused)
            .sensoryFeedback(.impact(weight: .light), trigger: favorited)
            .animation(Motion.snappy, value: model.isFavorite(result))
    }

    /// The viewer's actions, one touch and hold away, without leaving the stage.
    @ViewBuilder
    private var menu: some View {
        Button {
            model.toggleFavorite(result)
            favorited += 1
        } label: {
            model.isFavorite(result)
                ? Label("Remove from favorites", systemImage: "heart.slash")
                : Label("Favorite", systemImage: "heart")
        }
        if let onCompare {
            Button(action: onCompare) {
                Label("Compare with the shown take", systemImage: "rectangle.split.2x1")
            }
        }
        if model.promptText(of: result) != nil {
            Button {
                if model.reusePrompt(of: result) {
                    reused += 1
                    model.selectedTab = 0
                }
            } label: {
                Label("Use this prompt", systemImage: "text.insert")
            }
        }
        if model.canReuseSettings(of: result) {
            Button {
                if model.reuseSettings(of: result) {
                    reused += 1
                    model.selectedTab = 0
                }
            } label: {
                Label("Reuse run settings", systemImage: "slider.horizontal.3")
            }
            Button {
                if model.vary(result) {
                    reused += 1
                    model.selectedTab = 0
                }
            } label: {
                Label("Vary", systemImage: "dice")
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

// MARK: - Dither (desktop `dither.rs`)

/// The app's signature: round dots on an 8 x 8 Bayer grid in the accent colour. A dot grows
/// from nothing as the density under it passes its threshold, so the field swells and thins
/// instead of blinking, and every look fades out before its edge. The same density
/// functions as the desktop shader; drawn in a Canvas at up to 30 frames a second, and
/// still under Reduce Motion.
struct DitherField: View {
    enum Look: Equatable {
        /// A soft drifting band, behind the empty stage.
        case band
        /// A run with no preview yet: fills in from the middle as `progress` (0 to 1) grows.
        case developing(Double)
        /// A picture on its way: a slow sweep at a low density.
        case loading
        /// Offline: a quiet grey pool that does not move.
        case still
    }

    var look: Look
    /// Half sizes, in points, of a soft clearing in the middle that keeps text readable.
    var clearing: CGSize = .zero
    var cell: CGFloat = 7

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.colorScheme) private var scheme
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        let still = reduceMotion || look == .still || scenePhase != .active
        TimelineView(.animation(minimumInterval: 1.0 / 30.0, paused: still)) { context in
            let time = still ? 0 : context.date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: 3600)
            Canvas(rendersAsynchronously: true) { ctx, size in
                draw(in: &ctx, size: size, t: time + 21.5)
            }
        }
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    private var dotColor: Color {
        if look == .still { return Palette.text2 }
        return scheme == .dark ? Palette.accentText : Palette.accent
    }

    private var peak: Double {
        if look == .still { return 0.3 }
        return scheme == .dark ? 0.38 : 0.34
    }

    private func draw(in ctx: inout GraphicsContext, size: CGSize, t: Double) {
        guard size.width > 1, size.height > 1 else { return }
        let cols = Int(size.width / cell), rows = Int(size.height / cell)
        // Four opacity steps, one fill each, keep a frame to a handful of draw calls.
        var paths = [Path](repeating: Path(), count: 4)
        let grain = look == .band ? 110.0 : 42.0
        for cy in 0..<rows {
            for cx in 0..<cols {
                let centre = CGPoint(x: (CGFloat(cx) + 0.5) * cell, y: (CGFloat(cy) + 0.5) * cell)
                let u = Double(centre.x / size.width), v = Double(centre.y / size.height)
                var d = Self.density(look: look, u: u, v: v,
                                     qx: Double(CGFloat(cx) * cell) / grain,
                                     qy: Double(CGFloat(cy) * cell) / grain, t: t)
                if clearing.width > 0, clearing.height > 0 {
                    let kx = Double((centre.x - size.width / 2) / clearing.width)
                    let ky = Double((centre.y - size.height / 2) / clearing.height)
                    d *= 1 - 0.85 * exp(-(kx * kx + ky * ky))
                }
                let grow = min(max((d - Self.bayer(cx, cy)) / 0.22, 0), 1)
                guard grow > 0 else { continue }
                let r = 0.5 * cell * 0.74 * CGFloat(grow.squareRoot())
                let level = min(Int(min(d * 1.4, 1) * 4), 3)
                paths[level].addEllipse(in: CGRect(x: centre.x - r, y: centre.y - r, width: r * 2, height: r * 2))
            }
        }
        for (level, path) in paths.enumerated() where !path.isEmpty {
            let strength = 0.45 + 0.55 * (Double(level) + 0.5) / 4
            ctx.fill(path, with: .color(dotColor.opacity(peak * strength)))
        }
    }

    /// The 8 x 8 Bayer threshold for a cell, 0 to 1.
    static func bayer(_ x: Int, _ y: Int) -> Double {
        let x = x & 7, y = y & 7, z = x ^ y
        let v = ((z & 1) << 5) | ((y & 1) << 4) | ((z & 2) << 2) | ((y & 2) << 1) | ((z & 4) >> 1) | ((y & 4) >> 2)
        return (Double(v) + 0.5) / 64
    }

    private static func smoothstep(_ a: Double, _ b: Double, _ x: Double) -> Double {
        let t = min(max((x - a) / (b - a), 0), 1)
        return t * t * (3 - 2 * t)
    }

    private static func edge(_ u: Double, _ v: Double, _ wx: Double, _ wy: Double) -> Double {
        smoothstep(0, wx, u) * smoothstep(0, wx, 1 - u) * smoothstep(0, wy, v) * smoothstep(0, wy, 1 - v)
    }

    private static func sq(_ x: Double) -> Double { x * x }

    /// How lit a cell is, 0 to 1, at `u`, `v` across the field.
    static func density(look: Look, u: Double, v: Double, qx: Double, qy: Double, t: Double) -> Double {
        let a = sin(qx * 1.6 + qy * 0.7 - t * 0.31)
        let b = cos(qy * 1.25 - qx * 0.45 + t * 0.23)
        let c = sin((qx + qy) * 0.55 + t * 0.17)
        let f = min(max(0.5 + 0.28 * a * b + 0.22 * c, 0), 1)
        switch look {
        case .band:
            let line = 0.5 + 0.07 * sin(2 * .pi * u * 0.8 + t * 0.19) + 0.03 * sin(2 * .pi * u * 2.1 - t * 0.13)
            let band = exp(-sq((v - line) / 0.22))
            return band * (0.35 + 0.75 * f) * edge(u, v, 0.2, 0.12)
        case .developing, .loading:
            let r = (sq(u - 0.5) + sq((v - 0.5) * 0.8)).squareRoot()
            let progress: Double
            if case .developing(let p) = look { progress = min(max(p, 0), 1) } else { progress = -1 }
            let reach = progress < 0 ? 0.35 : 0.18 + 0.55 * progress
            let bloom = 1 - smoothstep(reach - 0.25, reach + 0.12, r)
            let base = progress < 0 ? 0.06 + 0.16 * bloom : 0.08 + 0.5 * bloom
            let s = (u + v * 0.6) / 1.6
            let w = (t * 0.3).truncatingRemainder(dividingBy: 1) * 1.7 - 0.35
            let sweep = exp(-sq((s - w) / 0.11))
            return (base * (0.2 + 1.1 * f) + 0.5 * sweep) * edge(u, v, 0.08, 0.08)
        case .still:
            let r = (sq(u - 0.5) + sq((v - 0.5) * 1.25)).squareRoot()
            return (1 - smoothstep(0.1, 0.62, r)) * (0.4 + 0.6 * f)
        }
    }
}
