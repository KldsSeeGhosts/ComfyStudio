import XCTest
@testable import ComfyStudio

/// The Gallery filters and day grouping, the Create strip and hero maths, favorites, and
/// the viewer's scoped paging.
final class GalleryTests: XCTestCase {

    private let calendar: Calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "America/Detroit")!
        return calendar
    }()

    /// 2026-12-10 15:00 Eastern.
    private var now: Date { Date(timeIntervalSince1970: 1_796_932_800) }

    private func take(_ id: String, workflow: String = "Anima", title: String = "a girl",
                      hoursAgo: Double = 0, media: String = "image") -> ResultItem {
        ResultItem(
            id: id, promptId: "run-\(id)", nodeId: "9",
            asset: Asset(filename: "\(id).png", subfolder: "", type: "output"),
            title: title, workflow: workflow, created: now.addingTimeInterval(-hoursAgo * 3600),
            duration: nil, media: media, byStudio: workflow != GalleryQuery.outsideRuns, prompt: [:])
    }

    // MARK: Query

    func testQueryFiltersByScopeWorkflowAndSearch() {
        let results = [
            take("a", workflow: "Anima", title: "red hair, cafe"),
            take("b", workflow: "Krea 2", title: "blue sky"),
            take("c", workflow: "Anima", title: "Blue dress"),
            take("d", workflow: GalleryQuery.outsideRuns, title: "castle"),
        ]
        var query = GalleryQuery()
        XCTAssertFalse(query.isFiltered)
        XCTAssertEqual(query.apply(results, favorites: []).map(\.id), ["a", "b", "c", "d"])

        query.scope = .favorites
        XCTAssertTrue(query.isFiltered)
        XCTAssertEqual(query.apply(results, favorites: ["c", "d"]).map(\.id), ["c", "d"])

        query = GalleryQuery(workflow: "Anima")
        XCTAssertEqual(query.apply(results, favorites: []).map(\.id), ["a", "c"])

        // Search is case-insensitive over prompts and workflow names; spaces alone don't filter.
        query = GalleryQuery(search: "BLUE")
        XCTAssertEqual(query.apply(results, favorites: []).map(\.id), ["b", "c"])
        query.search = "krea"
        XCTAssertEqual(query.apply(results, favorites: []).map(\.id), ["b"])
        query.search = "   "
        XCTAssertFalse(query.isFiltered)
        XCTAssertEqual(query.apply(results, favorites: []).count, 4)

        // All three at once.
        query = GalleryQuery(scope: .favorites, workflow: "Anima", search: "dress")
        XCTAssertEqual(query.apply(results, favorites: ["a", "c"]).map(\.id), ["c"])
    }

    func testWorkflowsAreMostRecentFirstWithOutsideRunsLast() {
        let results = [
            take("1", workflow: GalleryQuery.outsideRuns),
            take("2", workflow: "Krea 2"),
            take("3", workflow: "Anima"),
            take("4", workflow: "Krea 2"),
        ]
        XCTAssertEqual(GalleryQuery.workflows(in: results), ["Krea 2", "Anima", GalleryQuery.outsideRuns])
        XCTAssertEqual(GalleryQuery.workflows(in: []), [])
        XCTAssertEqual(GalleryQuery.label(for: GalleryQuery.outsideRuns), "From ComfyUI")
        XCTAssertEqual(GalleryQuery.label(for: "Anima"), "Anima")
    }

    // MARK: Grouping

    func testGroupsByDayNewestFirstWithUndatedLast() {
        let undated = ResultItem(
            id: "old", promptId: "p", nodeId: "9", asset: Asset(filename: "old.png", subfolder: "", type: "output"),
            title: "old", workflow: "Anima", created: Date(timeIntervalSince1970: 0),
            duration: nil, media: "image", byStudio: true, prompt: [:])
        let items = [
            take("t1", hoursAgo: 1),
            undated,
            take("t2", hoursAgo: 2),
            take("y1", hoursAgo: 24),
            take("w1", hoursAgo: 24 * 3),
            take("m1", hoursAgo: 24 * 40),
        ]
        let sections = GalleryGrouping.byDay(items, calendar: calendar, now: now)
        XCTAssertEqual(sections.map(\.title).first, "Today")
        XCTAssertEqual(sections[0].items.map(\.id), ["t1", "t2"])
        XCTAssertEqual(sections[1].title, "Yesterday")
        XCTAssertEqual(sections.last?.title, "Earlier")
        XCTAssertEqual(sections.last?.items.map(\.id), ["old"])
        XCTAssertEqual(sections.count, 5)
        // Every take lands in exactly one section, in its original order.
        XCTAssertEqual(sections.flatMap(\.items).count, items.count)
    }

    func testDayTitles() {
        let today = calendar.startOfDay(for: now)
        XCTAssertEqual(GalleryGrouping.title(for: today, calendar: calendar, now: now), "Today")
        let yesterday = calendar.date(byAdding: .day, value: -1, to: today)!
        XCTAssertEqual(GalleryGrouping.title(for: yesterday, calendar: calendar, now: now), "Yesterday")
        let lastYear = calendar.date(byAdding: .year, value: -1, to: today)!
        XCTAssertTrue(GalleryGrouping.title(for: lastYear, calendar: calendar, now: now).contains("2025"))
    }

    // MARK: Favorites

    func testFavoriteStoreRoundTripsAndModelToggles() throws {
        let suite = "GalleryTests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let store = FavoriteStore(defaults: defaults)
        XCTAssertEqual(store.load(), [])
        store.save(["b", "a"])
        XCTAssertEqual(store.load(), ["a", "b"])
        XCTAssertEqual(defaults.stringArray(forKey: FavoriteStore.key), ["a", "b"])
    }

    @MainActor
    func testModelFavoriteToggleSavesToItsStore() throws {
        let suite = "GalleryTests-\(UUID().uuidString)"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = StudioModel()
        model.favoriteStore = FavoriteStore(defaults: defaults)
        model.favoriteIds = []
        let item = take("fav")
        XCTAssertFalse(model.isFavorite(item))
        model.toggleFavorite(item)
        XCTAssertTrue(model.isFavorite(item))
        XCTAssertEqual(FavoriteStore(defaults: defaults).load(), ["fav"])
        model.toggleFavorite(item)
        XCTAssertFalse(model.isFavorite(item))
        XCTAssertEqual(FavoriteStore(defaults: defaults).load(), [])
    }

    // MARK: Create stage

    func testStripIsNewestImagesOnly() {
        let results = [take("1"), take("v", media: "video"), take("2"), take("3")]
        XCTAssertEqual(CreateStage.strip(results, limit: 2).map(\.id), ["1", "2"])
        XCTAssertEqual(CreateStage.strip(results, limit: 24).map(\.id), ["1", "2", "3"])
    }

    func testPickedTakeDropsWhenItLeaves() {
        let results = [take("1"), take("2"), take("v", media: "video")]
        XCTAssertEqual(CreateStage.picked("2", in: results), "2")
        XCTAssertNil(CreateStage.picked("gone", in: results))
        XCTAssertNil(CreateStage.picked("v", in: results))
        XCTAssertNil(CreateStage.picked(nil, in: results))
    }

    func testHeroSizeFitsTheSpaceAtTheAspect() {
        // Portrait take in a wide space: height-limited.
        XCTAssertEqual(CreateStage.heroSize(aspect: 0.5, in: CGSize(width: 500, height: 400)),
                       CGSize(width: 200, height: 400))
        // Landscape take in a tall space: width-limited.
        XCTAssertEqual(CreateStage.heroSize(aspect: 2, in: CGSize(width: 400, height: 600)),
                       CGSize(width: 400, height: 200))
        // Never below 120 pt, even in no space, and silly aspects are clamped.
        XCTAssertEqual(CreateStage.heroSize(aspect: 1, in: .zero), CGSize(width: 120, height: 120))
        let thin = CreateStage.heroSize(aspect: 0.01, in: CGSize(width: 400, height: 400))
        XCTAssertEqual(thin.height, 400)
        XCTAssertEqual(thin.width, 120)
    }

    func testCaptionNamesTheWorkflowAndTime() {
        let caption = CreateStage.caption(for: take("1", workflow: GalleryQuery.outsideRuns, hoursAgo: 1),
                                          now: now, calendar: calendar)
        XCTAssertTrue(caption.hasPrefix("From ComfyUI, "))
        let undated = ResultItem(
            id: "u", promptId: "p", nodeId: "9", asset: Asset(filename: "u.png", subfolder: "", type: "output"),
            title: "u", workflow: "Anima", created: Date(timeIntervalSince1970: 0),
            duration: nil, media: "image", byStudio: true, prompt: [:])
        XCTAssertEqual(CreateStage.caption(for: undated, now: now, calendar: calendar), "Anima")
    }

    // MARK: Viewer scope

    func testViewerScopeKeepsOrderAndOnlyScopedTakes() {
        let images = [take("1"), take("2"), take("3"), take("4")]
        XCTAssertEqual(ViewerPaging.scoped(images, to: nil).map(\.id), ["1", "2", "3", "4"])
        // Scope order does not matter; the newest-first order of the results does.
        XCTAssertEqual(ViewerPaging.scoped(images, to: ["4", "2"]).map(\.id), ["2", "4"])
        XCTAssertEqual(ViewerPaging.scoped(images, to: []).map(\.id), [])
    }

    func testGalleryGroupingHandles661TakesAcrossDays() {
        let items: [ResultItem] = (0..<661).map { i in
            take("take-\(i)", hoursAgo: Double(i % 96))
        }
        let sections = GalleryGrouping.byDay(items, calendar: calendar, now: now)
        XCTAssertEqual(sections.flatMap(\.items).count, 661)
        XCTAssertEqual(sections.first?.title, "Today")
    }
}
