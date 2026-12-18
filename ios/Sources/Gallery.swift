import SwiftUI

// MARK: - Gallery logic (desktop `library_views.rs` gallery)

/// What the gallery shows: every take, or favorites only, from one workflow or all, matching
/// a search over prompts and workflow names. Pure, so the filters are tested without views.
struct GalleryQuery: Equatable {
    enum Scope: String, CaseIterable, Hashable {
        case all, favorites
    }

    var scope: Scope = .all
    /// A workflow name from `workflows(in:)`, or nil for all of them.
    var workflow: String?
    var search = ""

    /// The name ComfyUI history gives runs this app did not submit.
    static let outsideRuns = "Server history"

    var isFiltered: Bool { scope != .all || workflow != nil || !trimmedSearch.isEmpty }

    private var trimmedSearch: String { search.trimmingCharacters(in: .whitespacesAndNewlines) }

    /// Newest first, as the results already are.
    func apply(_ results: [ResultItem], favorites: Set<String>) -> [ResultItem] {
        let needle = trimmedSearch
        return results.filter { result in
            if scope == .favorites, !favorites.contains(result.id) { return false }
            if let workflow, result.workflow != workflow { return false }
            if !needle.isEmpty,
               !result.title.localizedCaseInsensitiveContains(needle),
               !result.workflow.localizedCaseInsensitiveContains(needle) { return false }
            return true
        }
    }

    /// Each workflow once, the most recently used first, with outside runs last.
    static func workflows(in results: [ResultItem]) -> [String] {
        var seen = Set<String>()
        var names: [String] = []
        var outside = false
        for result in results {
            if result.workflow == outsideRuns {
                outside = true
                continue
            }
            if seen.insert(result.workflow).inserted { names.append(result.workflow) }
        }
        return outside ? names + [outsideRuns] : names
    }

    /// How a workflow reads in filters and captions.
    static func label(for workflow: String) -> String {
        workflow == outsideRuns ? "From ComfyUI" : workflow
    }
}

/// One day of takes in the gallery.
struct GallerySection: Identifiable, Equatable {
    let id: String
    let title: String
    let items: [ResultItem]
}

enum GalleryGrouping {
    /// Takes grouped by the day they were made, newest day first. Takes with no usable
    /// time (ComfyUI sent none) go last under "Earlier".
    static func byDay(_ items: [ResultItem], calendar: Calendar = .current, now: Date = Date()) -> [GallerySection] {
        var order: [String] = []
        var buckets: [String: (title: String, items: [ResultItem])] = [:]
        let undated = Date(timeIntervalSince1970: 946_684_800) // 2000-01-01
        let today = calendar.startOfDay(for: now)
        let yesterday = calendar.date(byAdding: .day, value: -1, to: today)
        let currentYear = calendar.component(.year, from: now)
        for item in items {
            let key: String
            let day: Date?
            if item.created < undated {
                key = "earlier"
                day = nil
            } else {
                let d = calendar.startOfDay(for: item.created)
                key = "\(Int(d.timeIntervalSince1970))"
                day = d
            }
            if buckets[key] == nil {
                order.append(key)
                let title = day.map {
                    Self.title(for: $0, calendar: calendar, today: today, yesterday: yesterday, currentYear: currentYear)
                } ?? "Earlier"
                buckets[key] = (title, [item])
            } else {
                buckets[key]?.items.append(item)
            }
        }
        // "Earlier" always trails, whatever order the takes arrived in.
        if let index = order.firstIndex(of: "earlier") {
            order.append(order.remove(at: index))
        }
        return order.compactMap { key in
            buckets[key].map { GallerySection(id: key, title: $0.title, items: $0.items) }
        }
    }

    static func title(for day: Date, calendar: Calendar, now: Date) -> String {
        let today = calendar.startOfDay(for: now)
        let yesterday = calendar.date(byAdding: .day, value: -1, to: today)
        let currentYear = calendar.component(.year, from: now)
        return title(for: day, calendar: calendar, today: today, yesterday: yesterday, currentYear: currentYear)
    }

    private static func title(
        for day: Date, calendar: Calendar, today: Date, yesterday: Date?, currentYear: Int
    ) -> String {
        if calendar.isDate(day, inSameDayAs: today) { return "Today" }
        if let yesterday, calendar.isDate(day, inSameDayAs: yesterday) { return "Yesterday" }
        if let days = calendar.dateComponents([.day], from: day, to: today).day, days < 7, days > 0 {
            return day.formatted(.dateTime.weekday(.wide))
        }
        if calendar.component(.year, from: day) == currentYear {
            return day.formatted(.dateTime.month(.wide).day())
        }
        return day.formatted(.dateTime.month(.wide).day().year())
    }
}

/// Favorite takes, kept on this device by result id.
struct FavoriteStore {
    var defaults: UserDefaults = .standard
    static let key = "favoriteTakes"

    func load() -> Set<String> {
        Set(defaults.stringArray(forKey: Self.key) ?? [])
    }

    func save(_ ids: Set<String>) {
        defaults.set(ids.sorted(), forKey: Self.key)
    }
}

extension StudioModel {
    func isFavorite(_ result: ResultItem) -> Bool { favoriteIds.contains(result.id) }

    func toggleFavorite(_ result: ResultItem) {
        if favoriteIds.contains(result.id) {
            favoriteIds.remove(result.id)
        } else {
            favoriteIds.insert(result.id)
        }
    }

    /// The take's exact settings with a fresh seed each run: the desktop's Vary.
    @discardableResult
    func vary(_ result: ResultItem) -> Bool {
        guard reuseSettings(of: result) else { return false }
        seedMode = .random
        return true
    }
}

// MARK: - Gallery view

/// A pushed take: its id and the ids the viewer pages through (the filtered gallery).
struct GalleryRoute: Hashable {
    let id: String
    let scope: [String]
}

/// Every take as a grid of thumbnails grouped by day, with filters for favorites and
/// workflow, search over prompts, and the queue on top while anything runs. Replaces the
/// old History list; the viewer pages within what the filters show.
struct GalleryView: View {
    @Bindable var model: StudioModel
    @Namespace private var zoom
    @State private var query = GalleryQuery()
    @State private var path: [GalleryRoute] = []
    @State private var filterChanges = 0
    @State private var cachedFiltered: [ResultItem] = []
    @State private var cachedSections: [GallerySection] = []
    @State private var cachedWorkflowNames: [String] = []
    @State private var cacheReady = false
    @ScaledMetric(relativeTo: .body) private var minTile: CGFloat = 104

    private func rebuildCache() {
        let items = query.apply(model.results, favorites: model.favoriteIds)
        cachedFiltered = items
        cachedSections = GalleryGrouping.byDay(items)
        cachedWorkflowNames = GalleryQuery.workflows(in: model.results)
        cacheReady = true
    }

    var body: some View {
        NavigationStack(path: $path) {
            content
                .background(Palette.ground)
                .navigationTitle("Gallery")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .principal) {
                        Text("Gallery").font(.displayM).accessibilityAddTraits(.isHeader)
                    }
                }
                .searchable(text: $query.search, prompt: "Search prompts")
                .navigationDestination(for: GalleryRoute.self) { route in
                    ViewerView(model: model, resultId: route.id, zoom: zoom, scope: route.scope)
                }
                .sensoryFeedback(.selection, trigger: filterChanges)
                .onAppear { rebuildCache() }
                .onChange(of: model.results) { _, _ in rebuildCache() }
                .onChange(of: model.favoriteIds) { _, _ in rebuildCache() }
                .onChange(of: query) { _, _ in rebuildCache() }
        }
    }

    @ViewBuilder
    private var content: some View {
        if model.results.isEmpty && model.queueEntries.isEmpty {
            emptyState
        } else {
            let items = cacheReady ? cachedFiltered : query.apply(model.results, favorites: model.favoriteIds)
            let sections = cacheReady ? cachedSections : GalleryGrouping.byDay(items)
            GeometryReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 20) {
                        filterBar
                        if !model.queueEntries.isEmpty {
                            VStack(alignment: .leading, spacing: 8) {
                                SectionLabel(text: "Running", count: "\(model.queueEntries.count)")
                                    .padding(.leading, 4)
                                QueueCard(model: model)
                            }
                            .transition(.opacity)
                        }
                        if items.isEmpty {
                            noMatches
                        } else {
                            let columns = columns(for: proxy.size.width)
                            ForEach(sections) { section in
                                VStack(alignment: .leading, spacing: 8) {
                                    SectionLabel(text: section.title, count: "\(section.items.count)")
                                        .padding(.leading, 4)
                                    LazyVGrid(columns: columns, spacing: 8) {
                                        ForEach(section.items) { result in
                                            tile(result, scope: items)
                                        }
                                    }
                                }
                            }
                        }
                    }
                    .padding(.horizontal, 16)
                    .padding(.top, 4)
                    .padding(.bottom, 24)
                    .animation(Motion.snappy, value: query)
                    .animation(Motion.snappy, value: model.queueEntries.isEmpty)
                }
                .scrollDismissesKeyboard(.immediately)
                .refreshable { await refresh() }
            }
        }
    }

    private func columns(for width: CGFloat) -> [GridItem] {
        let usable = max(width - 32, minTile)
        let count = max(3, Int((usable + 8) / (minTile + 8)))
        return Array(repeating: GridItem(.flexible(), spacing: 8), count: count)
    }

    @ViewBuilder
    private func tile(_ result: ResultItem, scope: [ResultItem]) -> some View {
        if result.media == "image" {
            GalleryTile(model: model, result: result, zoom: zoom, maxPixel: 420, cornerRadius: 12)
                .onTapGesture {
                    let ids = scope.lazy.filter { $0.media == "image" }.map(\.id)
                    path.append(GalleryRoute(id: result.id, scope: Array(ids)))
                }
        } else {
            Palette.well
                .aspectRatio(0.8, contentMode: .fit)
                .overlay {
                    Image(systemName: result.media == "video" ? "film" : "waveform")
                        .font(.title3)
                        .foregroundStyle(Palette.text3)
                }
                .clipShape(.rect(cornerRadius: 12, style: .continuous))
                .accessibilityElement()
                .accessibilityLabel("\(result.media == "video" ? "Video" : "Audio"), \(result.title)")
        }
    }

    // MARK: Filters

    private var filterBar: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                FilterChip(title: "All", selected: query.scope == .all) { setScope(.all) }
                FilterChip(title: "Favorites", systemImage: "heart", selected: query.scope == .favorites) {
                    setScope(.favorites)
                }
                workflowMenu
            }
        }
        .scrollIndicators(.hidden)
        .scrollClipDisabled(false)
        // Chips that run past the edge fade out instead of being cut.
        .mask {
            HStack(spacing: 0) {
                Rectangle()
                LinearGradient(colors: [.black, .black.opacity(0)], startPoint: .leading, endPoint: .trailing)
                    .frame(width: 16)
            }
        }
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
    }

    private var workflowMenu: some View {
        let names = cacheReady ? cachedWorkflowNames : GalleryQuery.workflows(in: model.results)
        return Menu {
            Button {
                setWorkflow(nil)
            } label: {
                Label("All workflows", systemImage: query.workflow == nil ? "checkmark" : "square.stack")
            }
            Section {
                ForEach(names, id: \.self) { name in
                    Button {
                        setWorkflow(name)
                    } label: {
                        if query.workflow == name {
                            Label(GalleryQuery.label(for: name), systemImage: "checkmark")
                        } else {
                            Text(GalleryQuery.label(for: name))
                        }
                    }
                }
            }
        } label: {
            FilterChipLabel(
                title: query.workflow.map(GalleryQuery.label(for:)) ?? "All workflows",
                systemImage: nil,
                trailingImage: "chevron.down",
                selected: query.workflow != nil
            )
        }
        .accessibilityLabel("Workflow filter")
        .accessibilityValue(query.workflow.map(GalleryQuery.label(for:)) ?? "All workflows")
    }

    private func setScope(_ scope: GalleryQuery.Scope) {
        guard query.scope != scope else { return }
        query.scope = scope
        filterChanges += 1
    }

    private func setWorkflow(_ name: String?) {
        guard query.workflow != name else { return }
        query.workflow = name
        filterChanges += 1
    }

    private func refresh() async {
        if model.connection == .offline { await model.connect() } else { await model.refreshNow() }
    }

    // MARK: Empty states

    @ViewBuilder
    private var noMatches: some View {
        if query.scope == .favorites && query.workflow == nil && query.search.isEmpty {
            DitherEmptyState(
                look: .band,
                title: "No favorites yet",
                message: "Tap the heart in the viewer, or touch and hold a take."
            ) { EmptyView() }
            .frame(minHeight: 320)
        } else {
            QuietEmpty(icon: "magnifyingglass", title: "No matches", message: "Try another filter or search.") {
                Button("Show all") {
                    query = GalleryQuery()
                    filterChanges += 1
                }
                .font(.studio(.subheadline, strong: true))
                .foregroundStyle(Palette.accentText)
                .frame(minHeight: 44)
            }
        }
    }

    @ViewBuilder
    private var emptyState: some View {
        switch model.connection {
        case .offline:
            DitherEmptyState(
                look: .still,
                title: "Not connected",
                message: "Takes come from \(model.serverName). Connect to see them."
            ) {
                Button("Connect") { Task { await model.connect() } }
                    .buttonStyle(AccentCapsuleButtonStyle())
            }
        case .connecting:
            DitherEmptyState(look: .loading, title: "Loading takes", message: nil) { EmptyView() }
        case .connected:
            DitherEmptyState(look: .band, title: "Nothing here yet", message: "Takes you make appear here.") {
                Button("Create") { model.selectedTab = 0 }
                    .buttonStyle(AccentCapsuleButtonStyle())
            }
        }
    }
}

// MARK: - Shared pieces

/// A filter chip: a capsule, pink when selected, 44 pt tall to the touch.
struct FilterChip: View {
    let title: String
    var systemImage: String?
    let selected: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            FilterChipLabel(title: title, systemImage: systemImage, trailingImage: nil, selected: selected)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? [.isSelected] : [])
    }
}

struct FilterChipLabel: View {
    let title: String
    let systemImage: String?
    let trailingImage: String?
    let selected: Bool

    var body: some View {
        HStack(spacing: 5) {
            if let systemImage {
                Image(systemName: selected ? "\(systemImage).fill" : systemImage)
                    .font(.studio(.footnote, strong: true))
            }
            Text(title).lineLimit(1)
            if let trailingImage {
                Image(systemName: trailingImage).font(.studio(.caption2, strong: true))
            }
        }
        .font(.studio(.subheadline, strong: true))
        .foregroundStyle(selected ? Palette.onAccent : Palette.text2)
        .padding(.horizontal, 14)
        .frame(height: 34)
        .background(selected ? Palette.accent : Palette.fill2, in: .capsule)
        .frame(minHeight: 44)
        .contentShape(.rect)
    }
}

/// The empty mark of a page: the dither behind a short title, a line and one action.
struct DitherEmptyState<Actions: View>: View {
    let look: DitherField.Look
    let title: String
    let message: String?
    @ViewBuilder var actions: Actions

    var body: some View {
        VStack(spacing: 10) {
            StudioMark()
                .frame(width: 54, height: 54)
            Text(title)
                .font(.displayM)
                .foregroundStyle(Palette.text1)
                .multilineTextAlignment(.center)
            if let message {
                Text(message)
                    .font(.studio(.subheadline))
                    .foregroundStyle(Palette.text2)
                    .multilineTextAlignment(.center)
            }
            actions
                .padding(.top, 6)
        }
        .padding(.horizontal, 32)
        .frame(maxWidth: 420)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background {
            DitherField(look: look, clearing: CGSize(width: 170, height: 90))
                .frame(height: 320)
        }
    }
}

/// An empty result inside a page that has other content: icon, title, line, no card.
struct QuietEmpty<Actions: View>: View {
    let icon: String
    let title: String
    let message: String
    @ViewBuilder var actions: Actions

    init(icon: String, title: String, message: String, @ViewBuilder actions: () -> Actions = { EmptyView() }) {
        self.icon = icon
        self.title = title
        self.message = message
        self.actions = actions()
    }

    var body: some View {
        VStack(spacing: 8) {
            Image(systemName: icon)
                .font(.title2)
                .foregroundStyle(Palette.text3)
            Text(title)
                .font(.studio(.headline))
                .foregroundStyle(Palette.text1)
            Text(message)
                .font(.studio(.subheadline))
                .foregroundStyle(Palette.text2)
                .multilineTextAlignment(.center)
            actions
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 48)
        .padding(.horizontal, 24)
    }
}

/// The one filled action on an empty page: a pink capsule, 44 pt tall.
struct AccentCapsuleButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.studio(.subheadline, strong: true))
            .foregroundStyle(Palette.onAccent)
            .padding(.horizontal, 20)
            .frame(minHeight: 44)
            .background(configuration.isPressed ? Palette.accentPressed : Palette.accent, in: .capsule)
            .contentShape(.capsule)
    }
}

// MARK: - Queue rows (shared by the gallery and the queue popover)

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
                Text(running ? "Running" : "Waiting").font(.studio(.subheadline, strong: true))
                Text(subtitle)
                    .font(.studio(.footnote).monospacedDigit())
                    .foregroundStyle(running ? Palette.accentText : Palette.text3)
            }
            Spacer()
            Button {
                Task { await model.cancel(promptId: promptId) }
            } label: {
                Image(systemName: "xmark.circle.fill")
                    .foregroundStyle(Palette.text3)
                    .frame(minWidth: 44, minHeight: 44)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(running ? "Stop run" : "Cancel run")
        }
        .accessibilityElement(children: .combine)
    }

    private var subtitle: String {
        guard running else { return "In the queue" }
        return model.progressMax > 0 ? "Step \(Int(model.progressValue)) of \(Int(model.progressMax))" : "Starting"
    }

    /// Running progress: 3pt accent ring over a neutral track, with the percentage inside.
    private var ring: some View {
        ZStack {
            Circle().stroke(Palette.fill2, lineWidth: 3)
            Circle()
                .trim(from: 0, to: min(max(model.progress, 0.02), 1))
                .stroke(Palette.accent, style: StrokeStyle(lineWidth: 3, lineCap: .round))
                .rotationEffect(.degrees(-90))
                .animation(Motion.linear, value: model.progress)
            Text("\(Int((model.progress * 100).rounded()))%")
                .font(.studio(.caption2).monospacedDigit())
                .foregroundStyle(Palette.text2)
        }
        .frame(width: 40, height: 40)
    }
}
