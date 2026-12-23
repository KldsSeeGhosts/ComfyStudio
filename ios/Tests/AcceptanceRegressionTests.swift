import Foundation
import XCTest
@testable import ComfyStudio

/// Shared state for the delayed /prompt stub below.
private final class StubPromptStore: @unchecked Sendable {
    static let shared = StubPromptStore()
    private let lock = NSLock()
    private var storedPromptId: String?
    private var storedDelay: TimeInterval = 1
    private var storedStatus = 200

    var promptId: String? { lock.lock(); defer { lock.unlock() }; return storedPromptId }
    var delay: TimeInterval { lock.lock(); defer { lock.unlock() }; return storedDelay }
    var statusCode: Int { lock.lock(); defer { lock.unlock() }; return storedStatus }

    func reset(delay: TimeInterval, statusCode: Int) {
        lock.lock(); defer { lock.unlock() }
        storedPromptId = nil; storedDelay = delay; storedStatus = statusCode
    }

    func record(_ promptId: String?) {
        lock.lock(); defer { lock.unlock() }
        storedPromptId = promptId
    }
}

private enum StubSyncError: Error { case timeout }

/// Holds the /prompt response so a test can deliver execution_start first.
private final class StubPromptURLProtocol: URLProtocol {
    override class func canInit(with request: URLRequest) -> Bool {
        request.url?.path == "/prompt" && request.httpMethod == "POST"
    }

    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        let store = StubPromptStore.shared
        // URLSession may deliver the body as a stream rather than httpBody.
        var body = request.httpBody
        if body == nil, let stream = request.httpBodyStream {
            stream.open()
            var data = Data()
            var buffer = [UInt8](repeating: 0, count: 4096)
            while stream.hasBytesAvailable {
                let count = stream.read(&buffer, maxLength: buffer.count)
                if count <= 0 { break }
                data.append(buffer, count: count)
            }
            stream.close()
            body = data
        }
        if let body,
           let object = try? JSONSerialization.jsonObject(with: body) as? [String: Any],
           let promptId = object["prompt_id"] as? String {
            store.record(promptId)
        } else {
            store.record("unparsed-\(body?.count ?? -1)")
        }
        Thread.sleep(forTimeInterval: store.delay)
        guard let url = request.url,
              let response = HTTPURLResponse(
                url: url, statusCode: store.statusCode, httpVersion: nil,
                headerFields: ["Content-Type": "application/json"]) else {
            client?.urlProtocol(self, didFailWithError: URLError(.badServerResponse))
            return
        }
        let payload = store.statusCode == 200
            ? #"{"prompt_id":"stub","number":1,"node_errors":{}}"#
            : #"{"error":{"message":"boom"},"node_errors":{}}"#
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(payload.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}

private final class StubRefreshRaceStore: @unchecked Sendable {
    static let shared = StubRefreshRaceStore()
    private let lock = NSLock()
    private var storedPaths: [String] = []

    var paths: [String] { lock.lock(); defer { lock.unlock() }; return storedPaths }

    func reset() {
        lock.lock(); defer { lock.unlock() }
        storedPaths = []
    }

    func record(_ path: String) {
        lock.lock(); defer { lock.unlock() }
        storedPaths.append(path)
    }
}

/// Simulates a parallel /history + /queue snapshot race where /history misses a run that
/// already left /queue, while /history/{prompt_id} returns its finished entry.
private final class StubRefreshRaceURLProtocol: URLProtocol {
    override class func canInit(with request: URLRequest) -> Bool {
        guard let path = request.url?.path else { return false }
        return path == "/queue" || path == "/interrupt" || path == "/history" || path.hasPrefix("/history/")
    }

    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        guard let url = request.url else {
            client?.urlProtocol(self, didFailWithError: URLError(.badURL))
            return
        }
        let path = url.path
        StubRefreshRaceStore.shared.record(path)

        let payload: String
        switch path {
        case "/queue":
            payload = #"{"queue_running":[],"queue_pending":[]}"#
        case "/history":
            payload = "{}"
        case "/history/race-run-1":
            payload = """
            {"race-run-1":{"prompt":[1,"race-run-1",{},{"studio_workflow":"Text to image","create_time":1763201000000}],"outputs":{"9":{"images":[{"filename":"race_0001.png","subfolder":"","type":"output"}]}},"status":{"status_str":"success","completed":true,"messages":[]}}}
            """
        default:
            payload = "{}"
        }
        guard let response = HTTPURLResponse(
            url: url, statusCode: 200, httpVersion: nil,
            headerFields: ["Content-Type": "application/json"]
        ) else {
            client?.urlProtocol(self, didFailWithError: URLError(.badServerResponse))
            return
        }
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(payload.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}

/// Serves /prompt, /queue, /history, /history/{id} and /view for missed-event recovery
/// tests: submissions are recorded with their client id, the queue and each history
/// entry are set by the test, and /view returns one tiny PNG.
private final class StubMissedEventStore: @unchecked Sendable {
    static let shared = StubMissedEventStore()
    private let lock = NSLock()
    private var storedSubmissions: [(promptId: String, clientId: String)] = []
    private var storedHistory: [String: String] = [:]
    private var storedRunning: [String] = []
    private var storedPending: [String] = []
    private var storedPromptDelay: TimeInterval = 0
    private var storedQueueFails = false
    private var storedHistoryEntryFails = false

    static let pngData = Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=") ?? Data()

    var submissions: [(promptId: String, clientId: String)] { lock.lock(); defer { lock.unlock() }; return storedSubmissions }
    var promptDelay: TimeInterval { lock.lock(); defer { lock.unlock() }; return storedPromptDelay }
    var queueFails: Bool { lock.lock(); defer { lock.unlock() }; return storedQueueFails }
    var historyEntryFails: Bool { lock.lock(); defer { lock.unlock() }; return storedHistoryEntryFails }

    func reset() {
        lock.lock(); defer { lock.unlock() }
        storedSubmissions = []
        storedHistory = [:]
        storedRunning = []
        storedPending = []
        storedPromptDelay = 0
        storedQueueFails = false
        storedHistoryEntryFails = false
    }

    func recordSubmission(promptId: String, clientId: String) {
        lock.lock(); defer { lock.unlock() }
        storedSubmissions.append((promptId, clientId))
    }

    func setHistory(_ promptId: String, _ entryJSON: String) {
        lock.lock(); defer { lock.unlock() }
        storedHistory[promptId] = entryJSON
    }

    func setQueue(running: [String], pending: [String]) {
        lock.lock(); defer { lock.unlock() }
        storedRunning = running
        storedPending = pending
    }

    func setPromptDelay(_ delay: TimeInterval) {
        lock.lock(); defer { lock.unlock() }
        storedPromptDelay = delay
    }

    func setQueueFails(_ fails: Bool) {
        lock.lock(); defer { lock.unlock() }
        storedQueueFails = fails
    }

    func setHistoryEntryFails(_ fails: Bool) {
        lock.lock(); defer { lock.unlock() }
        storedHistoryEntryFails = fails
    }

    func queueJSON() -> String {
        lock.lock(); defer { lock.unlock() }
        func items(_ ids: [String]) -> [[Any]] {
            ids.enumerated().map { [Double($0.offset + 1), $0.element, [String: Any](), [String: Any]()] }
        }
        let object: [String: Any] = ["queue_running": items(storedRunning), "queue_pending": items(storedPending)]
        guard let data = try? JSONSerialization.data(withJSONObject: object) else { return "{}" }
        return String(data: data, encoding: .utf8) ?? "{}"
    }

    func historyJSON() -> String {
        lock.lock(); defer { lock.unlock() }
        return "{" + storedHistory.map { "\"\($0.key)\":\($0.value)" }.joined(separator: ",") + "}"
    }

    func entryJSON(for promptId: String) -> String {
        lock.lock(); defer { lock.unlock() }
        guard let entry = storedHistory[promptId] else { return "{}" }
        return "{\"\(promptId)\":\(entry)}"
    }
}

private final class StubMissedEventURLProtocol: URLProtocol {
    override class func canInit(with request: URLRequest) -> Bool {
        guard let path = request.url?.path else { return false }
        return path == "/prompt" || path == "/queue" || path == "/history"
            || path.hasPrefix("/history/") || path == "/view" || path == "/interrupt"
    }

    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    private func requestBody(_ request: URLRequest) -> Data? {
        if let body = request.httpBody { return body }
        guard let stream = request.httpBodyStream else { return nil }
        stream.open()
        var data = Data()
        var buffer = [UInt8](repeating: 0, count: 4096)
        while stream.hasBytesAvailable {
            let count = stream.read(&buffer, maxLength: buffer.count)
            if count <= 0 { break }
            data.append(buffer, count: count)
        }
        stream.close()
        return data
    }

    private func respond(_ data: Data, contentType: String = "application/json", statusCode: Int = 200) {
        guard let url = request.url,
              let response = HTTPURLResponse(
                url: url, statusCode: statusCode, httpVersion: nil,
                headerFields: ["Content-Type": contentType]) else {
            client?.urlProtocol(self, didFailWithError: URLError(.badServerResponse))
            return
        }
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: data)
        client?.urlProtocolDidFinishLoading(self)
    }

    private func respondFailure() {
        respond(Data("{\"message\":\"stub failure\"}".utf8), statusCode: 500)
    }

    override func startLoading() {
        guard let url = request.url else {
            client?.urlProtocol(self, didFailWithError: URLError(.badURL))
            return
        }
        let store = StubMissedEventStore.shared
        let path = url.path
        switch path {
        case "/prompt":
            var promptId = "stub"
            var clientId = ""
            if let body = requestBody(request),
               let object = try? JSONSerialization.jsonObject(with: body) as? [String: Any] {
                promptId = object["prompt_id"] as? String ?? promptId
                clientId = object["client_id"] as? String ?? ""
            }
            store.recordSubmission(promptId: promptId, clientId: clientId)
            if store.promptDelay > 0 { Thread.sleep(forTimeInterval: store.promptDelay) }
            respond(Data("{\"prompt_id\":\"\(promptId)\",\"number\":1,\"node_errors\":{}}".utf8))
        case "/queue":
            if store.queueFails {
                respondFailure()
            } else {
                respond(Data((request.httpMethod == "POST" ? "{}" : store.queueJSON()).utf8))
            }
        case "/history":
            respond(Data(store.historyJSON().utf8))
        case "/view":
            respond(StubMissedEventStore.pngData, contentType: "image/png")
        case "/interrupt":
            respond(Data("{}".utf8))
        default:
            if store.historyEntryFails {
                respondFailure()
            } else {
                let promptId = String(path.dropFirst("/history/".count))
                respond(Data(store.entryJSON(for: promptId).utf8))
            }
        }
    }

    override func stopLoading() {}
}

/// Regression coverage for the confirmed acceptance blockers: workflow-switch keeping,
/// Auto eligibility across the typing pause, cancelled asset fetches, and viewer paging.
final class AcceptanceRegressionTests: XCTestCase {

    // MARK: Workflow carry decision (delayed and out-of-order switches)

    @MainActor func testCarryDecisionUntouchedLoadsDestinationAsSaved() {
        let saved = "masterpiece, best quality, alpine lake"
        let decision = StudioModel.workflowCarryDecision(
            sourceBaselinePromptText: saved,
            capturedPrompt: saved, livePrompt: saved,
            promptEditedDuringFlight: false, knownTags: [])
        XCTAssertNil(decision.subjectDraftText)
    }

    @MainActor func testCarryDecisionEmptyDraftLoadsDestinationAsSaved() {
        let decision = StudioModel.workflowCarryDecision(
            sourceBaselinePromptText: "",
            capturedPrompt: "", livePrompt: "",
            promptEditedDuringFlight: false, knownTags: [])
        XCTAssertNil(decision.subjectDraftText)
        let noBaseline = StudioModel.workflowCarryDecision(
            sourceBaselinePromptText: nil,
            capturedPrompt: "", livePrompt: "",
            promptEditedDuringFlight: false, knownTags: [])
        XCTAssertNil(noBaseline.subjectDraftText)
    }

    @MainActor func testCarryDecisionEditsDuringFlightWinIncludingClear() {
        let saved = "masterpiece, alpine lake"
        // Typed more while the file was in flight: the live text carries.
        let typed = StudioModel.workflowCarryDecision(
            sourceBaselinePromptText: saved,
            capturedPrompt: saved, livePrompt: "masterpiece, alpine lake at dusk",
            promptEditedDuringFlight: true, knownTags: [])
        XCTAssertEqual(typed.subjectDraftText, "masterpiece, alpine lake at dusk")
        // Cleared on purpose during the flight: the empty subject carries.
        let cleared = StudioModel.workflowCarryDecision(
            sourceBaselinePromptText: saved,
            capturedPrompt: saved, livePrompt: "",
            promptEditedDuringFlight: true, knownTags: [])
        XCTAssertEqual(cleared.subjectDraftText, "")
    }

    @MainActor func testCarryDecisionHeadOnlyEditDoesNotCarry() {
        // Only the head tags changed; the subject still matches the saved workflow,
        // so the destination loads as saved with its own subject.
        let decision = StudioModel.workflowCarryDecision(
            sourceBaselinePromptText: "masterpiece, alpine lake",
            capturedPrompt: "best quality, alpine lake", livePrompt: "best quality, alpine lake",
            promptEditedDuringFlight: false, knownTags: [])
        XCTAssertNil(decision.subjectDraftText)
    }

    // MARK: Auto eligibility through the typing delay

    @MainActor private func eligible(
        auto: Bool = true, connected: Bool = true, runState: StudioModel.RunState = .done,
        running: [String] = [], pending: Int = 0, finished: String? = "run-1"
    ) -> Bool {
        StudioModel.autoEligible(
            auto: auto, connected: connected, runState: runState,
            runningPromptIds: running, pendingCount: pending, finishedPromptId: finished)
    }

    @MainActor func testAutoEligibleAtFinish() {
        XCTAssertTrue(eligible())
        // The finished run may still be listed as running by the server.
        XCTAssertTrue(eligible(running: ["run-1"]))
    }

    @MainActor func testAutoIneligibleAfterManualStartDuringDelay() {
        // A manual Generate during the typing pause queues a different run.
        XCTAssertFalse(eligible(runState: .queued, running: ["run-2"]))
        XCTAssertFalse(eligible(running: ["run-2"]))
        XCTAssertFalse(eligible(pending: 1))
    }

    @MainActor func testAutoIneligibleAfterStopOrDisconnectDuringDelay() {
        XCTAssertFalse(eligible(auto: false))
        XCTAssertFalse(eligible(connected: false))
        XCTAssertFalse(eligible(runState: .failed))
        XCTAssertFalse(eligible(runState: .stopped))
    }

    // MARK: Asset fetch cancellation is not a timeout

    @MainActor func testCancelledFetchPublishesNoFailure() {
        XCTAssertNil(StudioModel.assetFailure(forError: CancellationError(), isCancelled: true))
        XCTAssertNil(StudioModel.assetFailure(
            forError: URLError(.cancelled), isCancelled: false))
        // Even a timeout-shaped error publishes nothing once the task is cancelled.
        XCTAssertNil(StudioModel.assetFailure(forError: URLError(.timedOut), isCancelled: true))
    }

    @MainActor func testRealFetchFailuresStillPublish() {
        XCTAssertEqual(
            StudioModel.assetFailure(
                forError: ComfyError.server(status: 404, message: "missing", code: nil),
                isCancelled: false),
            .missing)
        XCTAssertEqual(
            StudioModel.assetFailure(
                forError: ComfyError.server(status: 500, message: "boom", code: nil),
                isCancelled: false),
            .failed("Server error 500"))
        XCTAssertEqual(
            StudioModel.assetFailure(forError: URLError(.timedOut), isCancelled: false),
            .failed("Timed out"))
    }

    // MARK: Viewer paging alignment

    func testLivePageInsertShiftsIndexButKeepsOlderTake() {
        let pageIds = ["newest", "older", "oldest"]
        let before = ViewerPaging.visibleIds(isRunning: false, pageIds: pageIds, liveId: "live")
        XCTAssertEqual(ViewerPaging.index(of: "older", in: before), 1)
        let after = ViewerPaging.visibleIds(isRunning: true, pageIds: pageIds, liveId: "live")
        XCTAssertEqual(after, ["live", "newest", "older", "oldest"])
        XCTAssertEqual(ViewerPaging.index(of: "older", in: after), 2)
        XCTAssertEqual(ViewerPaging.index(of: "live", in: after), 0)
    }

    func testLivePageRemovalReturnsToNewest() {
        let after = ViewerPaging.visibleIds(isRunning: false, pageIds: ["run-1", "older"], liveId: "live")
        XCTAssertEqual(ViewerPaging.index(of: "live", in: after), 0)
        XCTAssertEqual(after[ViewerPaging.index(of: "live", in: after)], "run-1")
        XCTAssertEqual(ViewerPaging.index(of: nil, in: after), 0)
        XCTAssertEqual(ViewerPaging.index(of: "older", in: after), 1)
    }

    // MARK: Bounded live page set (selected ± 1, never the whole history)

    func testLiveWindowAtEdgesAndMiddle() {
        XCTAssertEqual(ViewerPaging.liveIndices(selectedIndex: 0, count: 200), [0, 1])
        XCTAssertEqual(ViewerPaging.liveIndices(selectedIndex: 100, count: 200), [99, 100, 101])
        XCTAssertEqual(ViewerPaging.liveIndices(selectedIndex: 199, count: 200), [198, 199])
        XCTAssertEqual(ViewerPaging.liveIndices(selectedIndex: 0, count: 1), [0])
        XCTAssertEqual(ViewerPaging.liveIndices(selectedIndex: 0, count: 0), [])
        // Out-of-range selections clamp to the nearest real page.
        XCTAssertEqual(ViewerPaging.liveIndices(selectedIndex: -3, count: 5), [0, 1])
        XCTAssertEqual(ViewerPaging.liveIndices(selectedIndex: 99, count: 5), [3, 4])
    }

    func testLiveWindowNeverExceedsThreeOverFullHistory() {
        let ids = (0..<200).map { "take-\($0)" }
        for selected in ids {
            let window = ViewerPaging.liveIds(selectedId: selected, ids: ids)
            XCTAssertLessThanOrEqual(window.count, 3)
            XCTAssertTrue(window.contains(selected))
        }
        XCTAssertEqual(ViewerPaging.liveIds(selectedId: nil, ids: ids), ["take-0", "take-1"])
        XCTAssertEqual(ViewerPaging.liveIds(selectedId: "take-5", ids: []), [])
    }

    func testLiveWindowFollowsTakeWhenLiveSlotAppears() {
        let pageIds = ["newest", "older", "oldest"]
        let running = ViewerPaging.visibleIds(isRunning: true, pageIds: pageIds, liveId: "live")
        // Older take selected: the same three takes stay alive, live slot is outside.
        XCTAssertEqual(ViewerPaging.liveIds(selectedId: "older", ids: running), ["newest", "older", "oldest"])
        // Newest selected: live page joins as the preceding neighbour.
        XCTAssertEqual(ViewerPaging.liveIds(selectedId: "newest", ids: running), ["live", "newest", "older"])
        // Live page selected: it and the newest take are alive.
        XCTAssertEqual(ViewerPaging.liveIds(selectedId: "live", ids: running), ["live", "newest"])
    }

    // MARK: Selection as live and history change

    func testRepairedSelectionKeepsOlderTakeWhenLiveAppears() {
        let ids = ViewerPaging.visibleIds(isRunning: true, pageIds: ["newest", "older"], liveId: "live")
        XCTAssertEqual(
            ViewerPaging.repairedSelection(selectedId: "older", ids: ids, isRunning: true, following: false, liveId: "live"),
            "older")
        // Following the newest: a starting run takes the viewer to the live page.
        XCTAssertEqual(
            ViewerPaging.repairedSelection(selectedId: "newest", ids: ids, isRunning: true, following: true, liveId: "live"),
            "live")
        // Already on the live page stays there.
        XCTAssertEqual(
            ViewerPaging.repairedSelection(selectedId: "live", ids: ids, isRunning: true, following: true, liveId: "live"),
            "live")
    }

    func testRepairedSelectionWhenSelectedVanishes() {
        // Live slot leaves while it is selected: land on the newest take.
        XCTAssertEqual(
            ViewerPaging.repairedSelection(selectedId: "live", ids: ["newest", "older"], isRunning: false, following: true, liveId: "live"),
            "newest")
        // Selected take deleted from history: land on the newest remaining take.
        XCTAssertEqual(
            ViewerPaging.repairedSelection(selectedId: "older", ids: ["newest", "oldest"], isRunning: false, following: false, liveId: "live"),
            "newest")
        // No selection yet, or no pages left.
        XCTAssertEqual(
            ViewerPaging.repairedSelection(selectedId: nil, ids: ["newest"], isRunning: false, following: false, liveId: "live"),
            "newest")
        XCTAssertNil(
            ViewerPaging.repairedSelection(selectedId: "newest", ids: [], isRunning: false, following: false, liveId: "live"))
        // A newer take landing does not move an older selection that is not following.
        XCTAssertEqual(
            ViewerPaging.repairedSelection(selectedId: "older", ids: ["brand-new", "newest", "older"], isRunning: false, following: false, liveId: "live"),
            "older")
    }

    // MARK: Drag settle and finger tracking bounds

    func testSettleIndexCrossesThresholdByOnePage() {
        let width: CGFloat = 400
        let threshold = width * 0.22
        XCTAssertEqual(ViewerPaging.settleIndex(currentIndex: 5, translation: -threshold - 1, width: width, count: 10), 6)
        XCTAssertEqual(ViewerPaging.settleIndex(currentIndex: 5, translation: threshold + 1, width: width, count: 10), 4)
        XCTAssertEqual(ViewerPaging.settleIndex(currentIndex: 5, translation: -threshold + 1, width: width, count: 10), 5)
        XCTAssertEqual(ViewerPaging.settleIndex(currentIndex: 5, translation: 0, width: width, count: 10), 5)
    }

    func testSettleIndexClampsAtBothEnds() {
        let width: CGFloat = 400
        XCTAssertEqual(ViewerPaging.settleIndex(currentIndex: 0, translation: width, width: width, count: 10), 0)
        XCTAssertEqual(ViewerPaging.settleIndex(currentIndex: 9, translation: -width, width: width, count: 10), 9)
        XCTAssertEqual(ViewerPaging.settleIndex(currentIndex: 0, translation: -width, width: width, count: 0), 0)
        XCTAssertEqual(ViewerPaging.settleIndex(currentIndex: 0, translation: -width, width: 0, count: 10), 0)
    }

    func testClampedDragTranslationNeverShowsMissingPage() {
        let width: CGFloat = 400
        // First page: dragging right (toward a previous page) shows nothing.
        XCTAssertEqual(ViewerPaging.clampedDragTranslation(120, currentIndex: 0, count: 10, width: width), 0)
        XCTAssertEqual(ViewerPaging.clampedDragTranslation(-120, currentIndex: 0, count: 10, width: width), -120)
        // Last page: dragging left shows nothing.
        XCTAssertEqual(ViewerPaging.clampedDragTranslation(-120, currentIndex: 9, count: 10, width: width), 0)
        XCTAssertEqual(ViewerPaging.clampedDragTranslation(120, currentIndex: 9, count: 10, width: width), 120)
        // Middle: full finger movement, capped at one page.
        XCTAssertEqual(ViewerPaging.clampedDragTranslation(900, currentIndex: 5, count: 10, width: width), width)
        XCTAssertEqual(ViewerPaging.clampedDragTranslation(-900, currentIndex: 5, count: 10, width: width), -width)
        XCTAssertEqual(ViewerPaging.clampedDragTranslation(50, currentIndex: 5, count: 0, width: width), 0)
    }

    // MARK: Snapshot registration before the submit await (early execution_start)

    private func stubPrompt() -> Prompt {
        [
            "1": PromptNode(classType: "CheckpointLoaderSimple", inputs: ["ckpt_name": .string("fixture.safetensors")]),
            "3": PromptNode(classType: "CLIPTextEncode", inputs: ["text": .string("alpine lake"), "clip": .array([.string("1"), .number(1)])]),
            "6": PromptNode(classType: "CLIPTextEncode", inputs: ["text": .string("blurry"), "clip": .array([.string("1"), .number(1)])]),
            "4": PromptNode(classType: "EmptyLatentImage", inputs: ["width": .number(512), "height": .number(512), "batch_size": .number(1)]),
            "5": PromptNode(classType: "KSampler", inputs: [
                "seed": .number(42), "steps": .number(20), "cfg": .number(7),
                "positive": .array([.string("3"), .number(0)]),
                "negative": .array([.string("6"), .number(0)]),
            ]),
        ]
    }

    @MainActor
    private func stubModel(slotBusy: Bool, status: Int, delay: TimeInterval) throws -> (StudioModel, Prompt) {
        StubPromptStore.shared.reset(delay: delay, statusCode: status)
        let configuration = URLSessionConfiguration.default
        configuration.protocolClasses = [StubPromptURLProtocol.self]
        configuration.urlCache = nil
        let client = try ComfyClient(
            server: "http://127.0.0.1:9", session: URLSession(configuration: configuration))
        let model = StudioModel()
        var settings = Settings.default
        settings.notifyWhenDone = false
        model.settings = settings
        let prompt = stubPrompt()
        model.workflow = Workflow(
            id: "test", name: "Text to image", prompt: prompt,
            pinned: [], bypassed: [], updated: Date(timeIntervalSince1970: 0), serverFile: nil)
        model.client = client
        model.connection = .connected
        model.runCount = 1
        // Fixed seeds make the effective submitted graph equal the fixture prompt;
        // random-seed recording has its own coverage in SavedGraphStateTests.
        model.seedMode = .fixed
        if slotBusy {
            model.queue = ComfyQueue(
                queueRunning: [QueueItem(number: 1, promptId: "running-1", prompt: [:], extra: [:])],
                queuePending: [])
        }
        return (model, prompt)
    }

    @MainActor
    private func waitForStubPromptId() async throws -> String {
        for _ in 0..<100 {
            if let promptId = StubPromptStore.shared.promptId { return promptId }
            try await Task.sleep(for: .milliseconds(50))
        }
        throw StubSyncError.timeout
    }

    /// execution_start reaches the model while the HTTP submit is still in flight.
    /// The snapshot registered before the await promotes, and stays active when
    /// the submit then succeeds.
    @MainActor
    func testEarlyExecutionStartPromotesPendingSnapshot() async throws {
        let (model, prompt) = try stubModel(slotBusy: true, status: 200, delay: 1.0)
        let generate = Task { await model.generate() }
        let promptId = try await waitForStubPromptId()
        model.handle(ComfyEvent(type: "execution_start", data: ["prompt_id": .string(promptId)]))
        await generate.value
        XCTAssertEqual(model.activeSnapshotPromptId, promptId)
        XCTAssertEqual(model.runningSnapshotPrompt, prompt)
        XCTAssertNil(model.pendingSnapshots[promptId])
    }

    /// Same early start, then the HTTP submit fails: the promoted active snapshot
    /// describes the executing job and must not be clobbered by the discard.
    @MainActor
    func testFailedSubmitDoesNotClobberPromotedSnapshot() async throws {
        let (model, prompt) = try stubModel(slotBusy: true, status: 500, delay: 1.0)
        let generate = Task { await model.generate() }
        let promptId = try await waitForStubPromptId()
        model.handle(ComfyEvent(type: "execution_start", data: ["prompt_id": .string(promptId)]))
        await generate.value
        XCTAssertEqual(model.runState, .failed)
        XCTAssertEqual(model.activeSnapshotPromptId, promptId)
        XCTAssertEqual(model.runningSnapshotPrompt, prompt)
        XCTAssertNil(model.pendingSnapshots[promptId])
    }

    /// Idle slot claims the active snapshot up front; a failed submit still
    /// clears it so no stale run row survives.
    @MainActor
    func testClaimedActiveSnapshotClearedOnSubmitFailure() async throws {
        let (model, _) = try stubModel(slotBusy: false, status: 500, delay: 0.2)
        await model.generate()
        XCTAssertEqual(model.runState, .failed)
        XCTAssertNil(model.activeSnapshotPromptId)
        XCTAssertTrue(model.pendingSnapshots.isEmpty)
    }

    /// Swapping the UNET file to Anima Turbo changes only the model. The sampler
    /// values stay as they are until the recommendation is applied on purpose,
    /// and swapping models never restores or rewrites them on its own.
    @MainActor
    func testTurboModelSwapLeavesSamplingUntilOptIn() {
        let model = StudioModel()
        let prompt: Prompt = [
            "1": PromptNode(classType: "UNETLoader", inputs: [
                "unet_name": .string("anima-base-v1.0.safetensors"),
            ]),
            "7": PromptNode(classType: "KSampler", inputs: [
                "model": .array([.string("1"), .number(0)]),
                "steps": .number(30),
                "cfg": .number(4),
                "sampler_name": .string("dpmpp_2m"),
                "scheduler": .string("karras"),
            ]),
        ]
        model.workflow = Workflow(
            id: "test", name: "Anima", prompt: prompt,
            pinned: [], bypassed: [], updated: Date(timeIntervalSince1970: 0), serverFile: nil)
        model.workflowName = "Anima"
        model.controls = PromptTransform.controlsFor(prompt, definitions: [:])

        func input(_ key: String) -> JSONValue? {
            model.workflow?.prompt["7"]?.inputs[key]
        }
        func setModel(_ name: String) {
            let control = try! XCTUnwrap(model.control(id: "1:unet_name"))
            model.setValue(control: control, value: .string(name))
        }

        setModel("One obsession_animaV5turbo.safetensors")
        XCTAssertEqual(input("steps"), .number(30), "model change alone leaves steps")
        XCTAssertEqual(input("cfg"), .number(4), "model change alone leaves CFG")
        XCTAssertEqual(input("sampler_name"), .string("dpmpp_2m"), "model change alone leaves sampler")
        XCTAssertEqual(input("scheduler"), .string("karras"), "model change alone leaves scheduler")
        XCTAssertEqual(model.recommendedSamplingProfile, PromptTransform.animaTurboProfile)

        XCTAssertTrue(model.applyRecommendedSampling())
        XCTAssertEqual(input("steps"), .number(10), "Turbo steps")
        XCTAssertEqual(input("cfg"), .number(1), "Turbo CFG")
        XCTAssertEqual(input("sampler_name"), .string("euler"), "Turbo sampler")
        XCTAssertEqual(input("scheduler"), .string("simple"), "Turbo scheduler")

        let steps = try! XCTUnwrap(model.control(id: "7:steps"))
        model.setValue(control: steps, value: .number(20))
        setModel("anima-base-v1.0.safetensors")
        XCTAssertEqual(input("steps"), .number(20), "hand edit kept")
        XCTAssertEqual(input("cfg"), .number(1), "no auto restore on model change")
        XCTAssertNil(model.recommendedSamplingProfile)
        XCTAssertFalse(model.applyRecommendedSampling())

        XCTAssertEqual(
            PromptTransform.samplingProfile(forModelFile: "ANIMA_TURBO.safetensors"),
            PromptTransform.animaTurboProfile)
        XCTAssertNil(PromptTransform.samplingProfile(forModelFile: "anima-base-v1.0.safetensors"))
        XCTAssertNil(PromptTransform.samplingProfile(forModelFile: "animagine-xl-turbo.safetensors"))

        XCTAssertEqual(
            PromptTransform.samplingProfile(forModelFile: "krea2_turbo_fp8_scaled.safetensors"),
            PromptTransform.krea2TurboProfile)
        XCTAssertEqual(
            PromptTransform.samplingProfile(forModelFile: "Krea2-Turbo.safetensors"),
            PromptTransform.krea2TurboProfile)
        XCTAssertNil(PromptTransform.samplingProfile(forModelFile: "sick_ollie_krea2_mxfp8.safetensors"))
        XCTAssertNil(PromptTransform.samplingProfile(forModelFile: "flux1-krea-dev-turbo.safetensors"))
    }
}

/// Switching workflows keeps the subject and swaps the head tags, as on the desktop.
final class PromptHeadTests: XCTestCase {
    /// The case table the desktop tests read too, from the source tree (simulator runs can
    /// read it in place).
    private func cases() throws -> [String: Any] {
        let url = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("crates/comfy-core/testdata/prompt_head_cases.json")
        let data = try Data(contentsOf: url)
        return try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])
    }

    private func known(_ c: [String: Any]) -> Set<String> {
        PromptHead.knownTags((c["known"] as? [String]) ?? [])
    }

    func testTheSharedCaseTablePasses() throws {
        let table = try cases()
        var n = 0
        for c in try XCTUnwrap(table["split"] as? [[String: Any]]) {
            let text = try XCTUnwrap(c["text"] as? String)
            let split = PromptHead.split(text, known: known(c))
            XCTAssertEqual(split.head, c["head"] as? String, "head of \(text.debugDescription)")
            XCTAssertEqual(split.subject, c["subject"] as? String, "subject of \(text.debugDescription)")
            n += 1
        }
        for c in try XCTUnwrap(table["template"] as? [[String: Any]]) {
            let text = try XCTUnwrap(c["text"] as? String)
            XCTAssertEqual(PromptHead.templateHead(text), c["head"] as? String, "template \(text.debugDescription)")
            n += 1
        }
        for c in try XCTUnwrap(table["carry"] as? [[String: Any]]) {
            let draft = try XCTUnwrap(c["draft"] as? String)
            let got = PromptHead.carry(draft, targetHead: try XCTUnwrap(c["target_head"] as? String), known: known(c))
            XCTAssertEqual(got, c["result"] as? String, "carry \(draft.debugDescription)")
            n += 1
        }
        for c in try XCTUnwrap(table["is_head_tag"] as? [[String: Any]]) {
            let tag = try XCTUnwrap(c["tag"] as? String)
            XCTAssertEqual(PromptHead.isHeadTag(tag), c["head"] as? Bool, "tag \(tag.debugDescription)")
            n += 1
        }
        for c in try XCTUnwrap(table["head_tag"] as? [[String: Any]]) {
            let text = try XCTUnwrap(c["text"] as? String)
            let tag = try XCTUnwrap(c["tag"] as? String)
            XCTAssertEqual(PromptHead.removeHeadTag(text, tag: tag, known: known(c)), c["remove"] as? String, "remove from \(text.debugDescription)")
            XCTAssertEqual(PromptHead.addHeadTag(text, tag: tag, known: known(c)), c["add"] as? String, "add to \(text.debugDescription)")
            n += 1
        }
        for c in try XCTUnwrap(table["lora_trigger"] as? [[String: Any]]) {
            let file = try XCTUnwrap(c["file"] as? String)
            XCTAssertEqual(PromptHead.loraTrigger(file), c["trigger"] as? String, "trigger of \(file)")
            n += 1
        }
        XCTAssertGreaterThanOrEqual(n, 40)
    }

    func testQuickLabelsShortenTheRealNames() {
        let names = [
            "10Eros Max Beta 7 - Two Pass", "Anima Aesthetic v1.1 - Beach",
            "JANIMA Anima - BunnySlop HiRes", "JANIMA Anima - Clean HiRes",
            "Krea2 Sick Ollie - Manga Sketch", "One Obsession Anima v5 Turbo - Beach",
        ]
        XCTAssertEqual(
            names.map { PromptHead.quickLabel($0, among: names) },
            ["10Eros Max Beta 7", "Anima Aesthetic v1.1", "BunnySlop HiRes", "Clean HiRes",
             "Krea2 Sick Ollie", "One Obsession Anima v5 Turbo"])
        XCTAssertEqual(PromptHead.quickLabel("SDXL", among: names), "SDXL")
    }

    func testTheTabRowShowsWholeTabsAndKeepsTheActiveOne() {
        let widths: [CGFloat] = [120, 100, 140, 160, 110]
        XCTAssertEqual(TabFitLayout.visible(widths: widths, limit: 600, spacing: 2, active: 0), [0, 1, 2, 3])
        XCTAssertEqual(TabFitLayout.visible(widths: widths, limit: 300, spacing: 2, active: 1), [0, 1])
        // The active tab past the edge takes the last place that fits.
        XCTAssertEqual(TabFitLayout.visible(widths: widths, limit: 300, spacing: 2, active: 4), [0, 4])
        XCTAssertEqual(TabFitLayout.visible(widths: widths, limit: 1000, spacing: 2, active: nil), [0, 1, 2, 3, 4])
    }

    @MainActor
    func testALoraSwitchTakesItsTriggerAndPinsOrderTheRow() throws {
        let model = StudioModel()
        let prompt: Prompt = [
            "1": PromptNode(classType: "CheckpointLoaderSimple", inputs: ["ckpt_name": .string("anima.safetensors")]),
            "8": PromptNode(classType: "LoraLoader", inputs: [
                "model": .array([.string("1"), .number(0)]), "clip": .array([.string("1"), .number(1)]),
                "lora_name": .string("BunnySlop_anima_v1.safetensors"),
                "strength_model": .number(0.8), "strength_clip": .number(0.8),
            ]),
            "2": PromptNode(classType: "CLIPTextEncode", inputs: [
                "text": .string("@sl0p, masterpiece, best quality, makima"),
                "clip": .array([.string("8"), .number(1)]),
            ]),
        ]
        model.workflow = Workflow(
            id: "test", name: "JANIMA Anima - BunnySlop HiRes", prompt: prompt,
            pinned: [], bypassed: [], updated: Date(timeIntervalSince1970: 0), serverFile: nil)
        model.controls = PromptTransform.controlsFor(prompt, definitions: [:])
        let main = try XCTUnwrap(ComposerPrompt.main(model.controls))
        model.setLora(nodeId: "8", on: false)
        XCTAssertFalse(model.loraIsOn("8"))
        XCTAssertEqual(model.control(id: main.id)?.value.stringValue, "masterpiece, best quality, makima")
        model.setLora(nodeId: "8", on: true)
        XCTAssertTrue(model.loraIsOn("8"))
        XCTAssertEqual(model.control(id: main.id)?.value.stringValue, "@sl0p, masterpiece, best quality, makima")

        model.quickPins = []
        model.workflowList = ["A", "B", "C"]
        model.toggleQuickPin("C")
        model.toggleQuickPin("B")
        XCTAssertEqual(model.quickOrder, ["C", "B", "A"])
        model.moveQuickPin("B", by: -1)
        XCTAssertEqual(model.quickOrder, ["B", "C", "A"])
        model.toggleQuickPin("B")
        XCTAssertEqual(model.quickOrder, ["C", "A", "B"])
        model.quickPins = []
    }

    /// A tap on the active tab cancels a switch still loading, and its file never applies.
    @MainActor
    func testTheActiveTabCancelsAPendingSwitch() async throws {
        let model = StudioModel()
        model.client = try ComfyClient(server: "http://127.0.0.1:9")
        model.workflowList = ["A", "B"]
        model.workflowName = "A"
        model.switchWorkflow(to: "B")
        XCTAssertEqual(model.pendingWorkflowName, "B")
        model.switchWorkflow(to: "A")
        XCTAssertNil(model.pendingWorkflowName)
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(model.workflowName, "A")
        XCTAssertNil(model.pendingWorkflowName)
    }

    func testDitherThresholdsMatchTheBayerMatrix() {
        // First row of the 8 x 8 Bayer matrix: 0 32 8 40 2 34 10 42.
        let row = (0..<8).map { Int(DitherField.bayer($0, 0) * 64 - 0.5) }
        XCTAssertEqual(row, [0, 32, 8, 40, 2, 34, 10, 42])
        XCTAssertEqual(Int(DitherField.bayer(0, 1) * 64 - 0.5), 48)
        // Every look fades to nothing at its edge.
        for look in [DitherField.Look.band, .developing(1), .loading] {
            XCTAssertEqual(DitherField.density(look: look, u: 0, v: 0.5, qx: 0, qy: 0, t: 3), 0, accuracy: 1e-9)
        }
    }

    @MainActor
    func testRefreshBackfillsMissingHistoryForCompletedPrompt() async throws {
        StubRefreshRaceStore.shared.reset()
        let configuration = URLSessionConfiguration.default
        configuration.protocolClasses = [StubRefreshRaceURLProtocol.self]
        configuration.urlCache = nil
        let client = try ComfyClient(
            server: "http://127.0.0.1:9", session: URLSession(configuration: configuration)
        )
        let model = StudioModel()
        model.client = client
        model.connection = .connected
        model.queue = ComfyQueue(
            queueRunning: [QueueItem(number: 1, promptId: "race-run-1", prompt: [:], extra: [:])],
            queuePending: []
        )

        let ok = await model.refresh()
        XCTAssertTrue(ok)
        XCTAssertTrue(model.queue.queueRunning.isEmpty)
        XCTAssertEqual(model.results.map(\.promptId), ["race-run-1"])
        XCTAssertEqual(model.results.first?.asset.filename, "race_0001.png")
        XCTAssertTrue(StubRefreshRaceStore.shared.paths.contains("/history/race-run-1"))
    }

    @MainActor
    func testCancelledPromptSkipsBackfillAndMissingPromptIsForgotten() async throws {
        StubRefreshRaceStore.shared.reset()
        let configuration = URLSessionConfiguration.default
        configuration.protocolClasses = [StubRefreshRaceURLProtocol.self]
        configuration.urlCache = nil
        let client = try ComfyClient(
            server: "http://127.0.0.1:9", session: URLSession(configuration: configuration)
        )
        let model = StudioModel()
        model.client = client
        model.connection = .connected
        model.queue = ComfyQueue(
            queueRunning: [],
            queuePending: [QueueItem(number: 1, promptId: "cancelled-run-1", prompt: [:], extra: ["studio_workflow": .string("Studio")])]
        )

        // Confirmed cancellation drops the prompt before refresh so /history/{id} is never queried.
        await model.cancel(promptId: "cancelled-run-1")
        XCTAssertFalse(StubRefreshRaceStore.shared.paths.contains("/history/cancelled-run-1"))

        // An externally vanished prompt with no history entry is tried at most twice, then forgotten.
        StubRefreshRaceStore.shared.reset()
        model.runState = .running
        model.progressPromptId = "vanished-run-1"
        for _ in 0..<4 {
            await model.refreshNow()
        }
        let backfillCalls = StubRefreshRaceStore.shared.paths.filter { $0 == "/history/vanished-run-1" }
        XCTAssertEqual(backfillCalls.count, 2)
    }

    // MARK: Missed live events never strand a foreground run

    private func missedEventPrompt() -> Prompt {
        [
            "1": PromptNode(classType: "CheckpointLoaderSimple", inputs: ["ckpt_name": .string("fixture.safetensors")]),
            "3": PromptNode(classType: "CLIPTextEncode", inputs: ["text": .string("alpine lake"), "clip": .array([.string("1"), .number(1)])]),
            "6": PromptNode(classType: "CLIPTextEncode", inputs: ["text": .string("blurry"), "clip": .array([.string("1"), .number(1)])]),
            "4": PromptNode(classType: "EmptyLatentImage", inputs: ["width": .number(512), "height": .number(512), "batch_size": .number(1)]),
            "5": PromptNode(classType: "KSampler", inputs: [
                "seed": .number(42), "steps": .number(20), "cfg": .number(7),
                "positive": .array([.string("3"), .number(0)]),
                "negative": .array([.string("6"), .number(0)]),
            ]),
        ]
    }

    @MainActor
    private func missedEventModel() throws -> StudioModel {
        StubMissedEventStore.shared.reset()
        let configuration = URLSessionConfiguration.default
        configuration.protocolClasses = [StubMissedEventURLProtocol.self]
        configuration.urlCache = nil
        let client = try ComfyClient(
            server: "http://127.0.0.1:9", session: URLSession(configuration: configuration))
        let model = StudioModel()
        var settings = Settings.default
        settings.notifyWhenDone = false
        model.settings = settings
        model.workflow = Workflow(
            id: "test", name: "Text to image", prompt: missedEventPrompt(),
            pinned: [], bypassed: [], updated: Date(timeIntervalSince1970: 0), serverFile: nil)
        model.client = client
        model.connection = .connected
        model.runCount = 1
        model.seedMode = .fixed
        model.missedEventPollInterval = 0.05
        return model
    }

    @MainActor
    private func waitUntil(timeout: TimeInterval = 10, condition: () -> Bool) async throws {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if condition() { return }
            try await Task.sleep(for: .milliseconds(25))
        }
        throw StubSyncError.timeout
    }

    @MainActor
    private func waitForSubmission(at index: Int = 0) async throws -> (promptId: String, clientId: String) {
        try await waitUntil { StubMissedEventStore.shared.submissions.count > index }
        return StubMissedEventStore.shared.submissions[index]
    }

    private func successEntryJSON(promptId: String) -> String {
        """
        {"prompt":[1,"\(promptId)",{"3":{"class_type":"CLIPTextEncode","inputs":{"text":"alpine lake"}}},{"studio_workflow":"Text to image","create_time":1763201000000}],"outputs":{"9":{"images":[{"filename":"take_0001.png","subfolder":"","type":"output"}]}},"status":{"status_str":"success","completed":true,"messages":[["execution_start",{"prompt_id":"\(promptId)","timestamp":1763201000000}],["execution_success",{"prompt_id":"\(promptId)","timestamp":1763201005000}]]}}
        """
    }

    private func errorEntryJSON(promptId: String) -> String {
        """
        {"prompt":[1,"\(promptId)",{},{"studio_workflow":"Text to image","create_time":1763201000000}],"outputs":{},"status":{"status_str":"error","completed":true,"messages":[["execution_start",{"prompt_id":"\(promptId)","timestamp":1763201000000}],["execution_error",{"prompt_id":"\(promptId)","node_type":"KSampler","exception_message":"CUDA out of memory","timestamp":1763201005000}]]}}
        """
    }

    /// The real interrupted shape: error status, completed false, and an
    /// execution_interrupted message as the terminal evidence.
    private func interruptedEntryJSON(promptId: String) -> String {
        """
        {"prompt":[1,"\(promptId)",{},{"studio_workflow":"Text to image","create_time":1763201000000}],"outputs":{},"status":{"status_str":"error","completed":false,"messages":[["execution_start",{"prompt_id":"\(promptId)","timestamp":1763201000000}],["execution_interrupted",{"prompt_id":"\(promptId)","timestamp":1763201005000}]]}}
        """
    }

    private func falseCompletedErrorEntryJSON(promptId: String) -> String {
        """
        {"prompt":[1,"\(promptId)",{},{"studio_workflow":"Text to image","create_time":1763201000000}],"outputs":{},"status":{"status_str":"error","completed":false,"messages":[["execution_start",{"prompt_id":"\(promptId)","timestamp":1763201000000}],["execution_error",{"prompt_id":"\(promptId)","node_type":"KSampler","exception_message":"CUDA out of memory","timestamp":1763201005000}]]}}
        """
    }

    /// An existing but unfinished entry: present in history, no terminal proof yet.
    private func unfinishedEntryJSON(promptId: String) -> String {
        """
        {"prompt":[1,"\(promptId)",{},{"studio_workflow":"Text to image","create_time":1763201000000}],"outputs":{},"status":{"status_str":"success","completed":false,"messages":[["execution_start",{"prompt_id":"\(promptId)","timestamp":1763201000000}]]}}
        """
    }

    @MainActor func testTerminalOutcomeClassification() throws {
        func entry(statusStr: String?, completed: Bool?, messages: String) throws -> HistoryEntry {
            let statusJSON = statusStr.map { "\"\($0)\"" } ?? "null"
            let completedJSON = completed.map { "\($0)" } ?? "null"
            let json = "{\"status\":{\"status_str\":\(statusJSON),\"completed\":\(completedJSON),\"messages\":\(messages)}}"
            return try JSONDecoder().decode(HistoryEntry.self, from: Data(json.utf8))
        }
        XCTAssertNil(StudioModel.terminalOutcome(of: nil))
        XCTAssertNil(try StudioModel.terminalOutcome(of: entry(statusStr: "success", completed: false, messages: "[]")))
        XCTAssertNil(try StudioModel.terminalOutcome(of: entry(statusStr: "success", completed: nil, messages: "[]")))
        XCTAssertEqual(try StudioModel.terminalOutcome(of: entry(statusStr: "success", completed: true, messages: "[]")), .success)
        XCTAssertEqual(
            try StudioModel.terminalOutcome(of: entry(statusStr: "success", completed: true, messages: #" [["execution_success",{"prompt_id":"x"}]]"#)),
            .success)
        XCTAssertEqual(
            try StudioModel.terminalOutcome(of: entry(statusStr: "error", completed: true, messages: #" [["execution_error",{"node_type":"KSampler","exception_message":"CUDA out of memory"}]]"#)),
            .error("KSampler: CUDA out of memory"))
        XCTAssertEqual(
            try StudioModel.terminalOutcome(of: entry(statusStr: "error", completed: true, messages: "[]")),
            .error("Execution failed."))
        XCTAssertEqual(
            try StudioModel.terminalOutcome(of: entry(statusStr: "success", completed: true, messages: #" [["execution_interrupted",{"prompt_id":"x"}]]"#)),
            .interrupted)
        // An error message wins over success-shaped fields: never a false success.
        XCTAssertEqual(
            try StudioModel.terminalOutcome(of: entry(statusStr: "success", completed: true, messages: #" [["execution_success",{}],["execution_error",{"exception_message":"boom"}]]"#)),
            .error("Workflow: boom"))
        // Explicit interrupt and error evidence resolves before the completed
        // flag. Real interrupted entries carry status_str "error" with
        // completed false; interruption wins ahead of that plain error status.
        XCTAssertEqual(
            try StudioModel.terminalOutcome(of: entry(statusStr: "error", completed: false, messages: #" [["execution_start",{"prompt_id":"x"}],["execution_interrupted",{"prompt_id":"x"}]]"#)),
            .interrupted)
        XCTAssertEqual(
            try StudioModel.terminalOutcome(of: entry(statusStr: "error", completed: nil, messages: #" [["execution_interrupted",{"prompt_id":"x"}]]"#)),
            .interrupted)
        XCTAssertEqual(
            try StudioModel.terminalOutcome(of: entry(statusStr: "error", completed: false, messages: #" [["execution_start",{"prompt_id":"x"}],["execution_error",{"node_type":"KSampler","exception_message":"CUDA out of memory"}]]"#)),
            .error("KSampler: CUDA out of memory"))
        XCTAssertEqual(
            try StudioModel.terminalOutcome(of: entry(statusStr: "error", completed: false, messages: "[]")),
            .error("Execution failed."))
        // An error message still wins over success-shaped fields before the
        // completed guard, and success without completion proof stays nil.
        XCTAssertEqual(
            try StudioModel.terminalOutcome(of: entry(statusStr: "success", completed: false, messages: #" [["execution_success",{}],["execution_error",{"exception_message":"boom"}]]"#)),
            .error("Workflow: boom"))
        XCTAssertNil(
            try StudioModel.terminalOutcome(of: entry(statusStr: "success", completed: false, messages: #" [["execution_success",{"prompt_id":"x"}]]"#)))
    }

    /// The production shape: POST succeeds, no socket event ever arrives, and the
    /// server has long finished. Recovery proves the finish from history and
    /// settles through the normal completion path.
    @MainActor func testMissedEventSuccessAfterPostWithNoWebSocketEvents() async throws {
        let model = try missedEventModel()
        defer { model.disconnect() }
        await model.generate()
        let submission = try await waitForSubmission()
        XCTAssertEqual(model.runState, .queued)
        XCTAssertFalse(submission.clientId.isEmpty)

        StubMissedEventStore.shared.setHistory(submission.promptId, successEntryJSON(promptId: submission.promptId))
        try await waitUntil { model.runState == .done && model.finishedRuns == 1 }

        XCTAssertTrue(model.results.contains { $0.promptId == submission.promptId })
        XCTAssertNotNil(model.latestImage)
        XCTAssertTrue(model.submittedPromptIds.isEmpty)
        XCTAssertNil(model.activeSnapshotPromptId)
        XCTAssertFalse(model.isRunning)

        // Settled once: further recovery ticks change nothing and submit nothing.
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(model.finishedRuns, 1)
        XCTAssertEqual(StubMissedEventStore.shared.submissions.count, 1)
    }

    /// Missing history while the server still lists the run, then a transient empty
    /// queue slot with history still missing: neither settles the run. The fresh
    /// queue proof that the owned run is executing promotes Queued to Running
    /// when the socket missed the start, without settling anything.
    @MainActor func testMissingHistoryWhileQueuedOrRunningNeverSettles() async throws {
        let model = try missedEventModel()
        defer { model.disconnect() }
        await model.generate()
        let submission = try await waitForSubmission()

        StubMissedEventStore.shared.setQueue(running: [submission.promptId], pending: [])
        try await waitUntil { model.runState == .running }
        try await Task.sleep(for: .milliseconds(400))
        XCTAssertEqual(model.runState, .running)
        XCTAssertEqual(model.finishedRuns, 0)
        XCTAssertTrue(model.isRunning)
        XCTAssertTrue(model.submittedPromptIds.contains(submission.promptId))

        StubMissedEventStore.shared.setQueue(running: [], pending: [])
        try await Task.sleep(for: .milliseconds(400))
        XCTAssertEqual(model.runState, .running)
        XCTAssertEqual(model.finishedRuns, 0)
        XCTAssertTrue(model.submittedPromptIds.contains(submission.promptId))

        StubMissedEventStore.shared.setHistory(submission.promptId, successEntryJSON(promptId: submission.promptId))
        try await waitUntil { model.runState == .done && model.finishedRuns == 1 }
    }

    /// A missed execution_error proves from history as a failure, never a success,
    /// and stops Auto like the live event does.
    @MainActor func testMissedEventServerErrorSettlesFailedNotSuccess() async throws {
        let model = try missedEventModel()
        defer { model.disconnect() }
        model.auto = true
        await model.generate()
        let submission = try await waitForSubmission()

        StubMissedEventStore.shared.setHistory(submission.promptId, errorEntryJSON(promptId: submission.promptId))
        try await waitUntil { model.runState == .failed }

        XCTAssertEqual(model.failedRuns, 1)
        XCTAssertEqual(model.finishedRuns, 0)
        XCTAssertFalse(model.auto)
        XCTAssertEqual(model.errorText, "KSampler: CUDA out of memory")
        XCTAssertNil(model.latestImage)
        XCTAssertTrue(model.submittedPromptIds.isEmpty)

        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(model.failedRuns, 1)
        XCTAssertEqual(StubMissedEventStore.shared.submissions.count, 1)
    }

    /// Recovery settles the finish and Auto queues the next run; late duplicate
    /// success events for the settled run must not queue another one.
    @MainActor func testLateDuplicateSuccessAfterRecoveryDoesNotRepeatAuto() async throws {
        let model = try missedEventModel()
        defer { model.disconnect() }
        model.auto = true
        await model.generate()
        let first = try await waitForSubmission()

        StubMissedEventStore.shared.setHistory(first.promptId, successEntryJSON(promptId: first.promptId))
        try await waitUntil { StubMissedEventStore.shared.submissions.count == 2 && model.finishedRuns == 1 }
        _ = try await waitForSubmission(at: 1)

        model.handle(ComfyEvent(type: "execution_success", data: ["prompt_id": .string(first.promptId)]))
        model.handle(ComfyEvent(type: "execution_success", data: ["prompt_id": .string(first.promptId)]))
        // Late start/progress for the settled run must not resurrect its state either.
        model.handle(ComfyEvent(type: "execution_start", data: ["prompt_id": .string(first.promptId)]))
        model.handle(ComfyEvent(type: "progress", data: ["prompt_id": .string(first.promptId), "value": .number(3), "max": .number(10)]))
        try await Task.sleep(for: .milliseconds(400))

        XCTAssertEqual(StubMissedEventStore.shared.submissions.count, 2)
        XCTAssertEqual(model.finishedRuns, 1)
        XCTAssertEqual(model.runState, .queued)
    }

    /// Ordinary live success plus Auto: recovery ticks afterwards must not settle
    /// the finished run again or queue a duplicate Auto run.
    @MainActor func testWebSocketSuccessAutoSafetyNotDuplicatedByRecovery() async throws {
        let model = try missedEventModel()
        defer { model.disconnect() }
        model.auto = true
        await model.generate()
        let first = try await waitForSubmission()

        StubMissedEventStore.shared.setHistory(first.promptId, successEntryJSON(promptId: first.promptId))
        model.handle(ComfyEvent(type: "execution_start", data: ["prompt_id": .string(first.promptId)]))
        model.handle(ComfyEvent(type: "execution_success", data: ["prompt_id": .string(first.promptId)]))
        try await waitUntil { StubMissedEventStore.shared.submissions.count == 2 && model.finishedRuns == 1 }

        try await Task.sleep(for: .milliseconds(400))
        XCTAssertEqual(StubMissedEventStore.shared.submissions.count, 2)
        XCTAssertEqual(model.finishedRuns, 1)
    }

    /// The sid the server reports on status events becomes the client_id of later
    /// POSTs, so queued runs route to the live socket session.
    @MainActor func testServerSessionIdAdoptedForSubsequentSubmits() async throws {
        let model = try missedEventModel()
        defer { model.disconnect() }
        await model.generate()
        let first = try await waitForSubmission()
        XCTAssertFalse(first.clientId.isEmpty)
        XCTAssertNotEqual(first.clientId, "server-assigned-sid")

        model.handle(ComfyEvent(type: "status", data: ["sid": .string("server-assigned-sid"), "status": .object([:])]))
        await model.generate()
        let second = try await waitForSubmission(at: 1)
        XCTAssertEqual(second.clientId, "server-assigned-sid")

        model.handle(ComfyEvent(type: "status", data: ["sid": .string("server-assigned-sid"), "status": .object([:])]))
        await model.generate()
        let third = try await waitForSubmission(at: 2)
        XCTAssertEqual(third.clientId, "server-assigned-sid")
    }

    /// A finish that lands while the POST is still in flight settles once, and the
    /// recovery loop started after the POST never counts it again.
    @MainActor func testFastFinishBeforePostReturnsSettlesOnce() async throws {
        let model = try missedEventModel()
        defer { model.disconnect() }
        StubMissedEventStore.shared.setPromptDelay(0.8)
        let generate = Task { await model.generate() }
        let submission = try await waitForSubmission()

        StubMissedEventStore.shared.setHistory(submission.promptId, successEntryJSON(promptId: submission.promptId))
        model.handle(ComfyEvent(type: "execution_success", data: ["prompt_id": .string(submission.promptId)]))
        await generate.value
        try await waitUntil {
            model.runState == .done && model.results.contains { $0.promptId == submission.promptId }
        }
        try await Task.sleep(for: .milliseconds(200))
        let settledCount = model.finishedRuns
        XCTAssertTrue(model.submittedPromptIds.isEmpty)
        XCTAssertNil(model.activeSnapshotPromptId)
        XCTAssertNotNil(model.latestImage)

        try await Task.sleep(for: .milliseconds(400))
        XCTAssertEqual(model.finishedRuns, settledCount)
        XCTAssertEqual(StubMissedEventStore.shared.submissions.count, 1)
    }

    /// A queued batch settles in order with no socket events at all: Auto holds
    /// while the second run is still queued, then fires exactly once at the last
    /// (one more batch of runCount runs, never a duplicate for the first entry).
    @MainActor func testRecoverySettlesQueuedBatchInOrder() async throws {
        let model = try missedEventModel()
        defer { model.disconnect() }
        model.runCount = 2
        model.auto = true
        await model.generate()
        let first = try await waitForSubmission(at: 0)
        let second = try await waitForSubmission(at: 1)
        XCTAssertNotEqual(first.promptId, second.promptId)

        StubMissedEventStore.shared.setQueue(running: [], pending: [second.promptId])
        StubMissedEventStore.shared.setHistory(first.promptId, successEntryJSON(promptId: first.promptId))
        try await waitUntil { model.finishedRuns == 1 }
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(StubMissedEventStore.shared.submissions.count, 2)
        XCTAssertTrue(model.auto)

        StubMissedEventStore.shared.setQueue(running: [], pending: [])
        StubMissedEventStore.shared.setHistory(second.promptId, successEntryJSON(promptId: second.promptId))
        try await waitUntil { model.finishedRuns == 2 && StubMissedEventStore.shared.submissions.count == 4 }
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(model.finishedRuns, 2)
        XCTAssertEqual(StubMissedEventStore.shared.submissions.count, 4)
    }

    /// The real interrupted shape (status_str error, completed false,
    /// execution_interrupted) settles stopped through recovery, once.
    @MainActor func testMissedInterruptionWithCompletedFalseSettlesStopped() async throws {
        let model = try missedEventModel()
        defer { model.disconnect() }
        await model.generate()
        let submission = try await waitForSubmission()

        StubMissedEventStore.shared.setHistory(submission.promptId, interruptedEntryJSON(promptId: submission.promptId))
        try await waitUntil { model.runState == .stopped }

        XCTAssertEqual(model.finishedRuns, 0)
        XCTAssertEqual(model.failedRuns, 0)
        XCTAssertTrue(model.submittedPromptIds.isEmpty)
        XCTAssertNil(model.activeSnapshotPromptId)

        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(model.finishedRuns, 0)
        XCTAssertEqual(model.failedRuns, 0)
        XCTAssertEqual(StubMissedEventStore.shared.submissions.count, 1)
    }

    /// An execution_error with completed false still settles failed, never success.
    @MainActor func testMissedErrorWithCompletedFalseSettlesFailed() async throws {
        let model = try missedEventModel()
        defer { model.disconnect() }
        model.auto = true
        await model.generate()
        let submission = try await waitForSubmission()

        StubMissedEventStore.shared.setHistory(
            submission.promptId, falseCompletedErrorEntryJSON(promptId: submission.promptId))
        try await waitUntil { model.runState == .failed }

        XCTAssertEqual(model.failedRuns, 1)
        XCTAssertEqual(model.finishedRuns, 0)
        XCTAssertFalse(model.auto)
        XCTAssertEqual(model.errorText, "KSampler: CUDA out of memory")
        XCTAssertTrue(model.submittedPromptIds.isEmpty)

        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(model.failedRuns, 1)
        XCTAssertEqual(StubMissedEventStore.shared.submissions.count, 1)
    }

    /// An existing unfinished history entry is not confirmed absence: past the
    /// grace it still settles nothing, and a later proven finish recovers Done.
    @MainActor func testUnfinishedHistoryPastGraceNeverSettlesAsVanished() async throws {
        let model = try missedEventModel()
        defer { model.disconnect() }
        model.missedEventAbsenceGrace = 0.3
        await model.generate()
        let submission = try await waitForSubmission()

        StubMissedEventStore.shared.setQueue(running: [], pending: [])
        StubMissedEventStore.shared.setHistory(
            submission.promptId, unfinishedEntryJSON(promptId: submission.promptId))
        try await Task.sleep(for: .milliseconds(900))

        XCTAssertEqual(model.runState, .queued)
        XCTAssertEqual(model.finishedRuns, 0)
        XCTAssertEqual(model.failedRuns, 0)
        XCTAssertTrue(model.submittedPromptIds.contains(submission.promptId))
        XCTAssertEqual(StubMissedEventStore.shared.submissions.count, 1)

        StubMissedEventStore.shared.setHistory(submission.promptId, successEntryJSON(promptId: submission.promptId))
        try await waitUntil { model.runState == .done && model.finishedRuns == 1 }
        XCTAssertNotNil(model.latestImage)
    }

    /// Failed history reads and failed queue reads are unknown, not absence:
    /// past the grace neither settles, and recovery still lands the proven finish.
    @MainActor func testFailedReadsPastGraceNeverSettleAsVanished() async throws {
        let model = try missedEventModel()
        defer { model.disconnect() }
        model.missedEventAbsenceGrace = 0.3
        await model.generate()
        let submission = try await waitForSubmission()

        StubMissedEventStore.shared.setQueue(running: [], pending: [])
        StubMissedEventStore.shared.setHistoryEntryFails(true)
        try await Task.sleep(for: .milliseconds(900))
        XCTAssertEqual(model.runState, .queued)
        XCTAssertEqual(model.finishedRuns, 0)
        XCTAssertEqual(model.failedRuns, 0)
        XCTAssertTrue(model.submittedPromptIds.contains(submission.promptId))

        StubMissedEventStore.shared.setHistoryEntryFails(false)
        StubMissedEventStore.shared.setQueueFails(true)
        try await Task.sleep(for: .milliseconds(900))
        XCTAssertEqual(model.runState, .queued)
        XCTAssertEqual(model.finishedRuns, 0)
        XCTAssertEqual(model.failedRuns, 0)
        XCTAssertTrue(model.submittedPromptIds.contains(submission.promptId))
        XCTAssertEqual(StubMissedEventStore.shared.submissions.count, 1)

        StubMissedEventStore.shared.setQueueFails(false)
        StubMissedEventStore.shared.setHistory(submission.promptId, successEntryJSON(promptId: submission.promptId))
        try await waitUntil { model.runState == .done && model.finishedRuns == 1 }
        XCTAssertNotNil(model.latestImage)
    }

    /// True continuous confirmed absence from both queue and history settles
    /// failed once, only after the grace.
    @MainActor func testTrueAbsencePastGraceSettlesFailedOnce() async throws {
        let model = try missedEventModel()
        defer { model.disconnect() }
        model.missedEventAbsenceGrace = 0.3
        model.auto = true
        await model.generate()
        let submission = try await waitForSubmission()

        StubMissedEventStore.shared.setQueue(running: [], pending: [])
        try await waitUntil { model.runState == .failed }

        XCTAssertEqual(model.failedRuns, 1)
        XCTAssertEqual(model.finishedRuns, 0)
        XCTAssertFalse(model.auto)
        XCTAssertEqual(model.errorText, "The run left the server queue without finishing.")
        XCTAssertTrue(model.submittedPromptIds.isEmpty)
        XCTAssertNil(model.activeSnapshotPromptId)

        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(model.failedRuns, 1)
        XCTAssertEqual(StubMissedEventStore.shared.submissions.count, 1)
    }

    /// Pending stays Queued and an unrelated running job changes nothing. The
    /// owned run seen in queueRunning promotes Queued to Running with the
    /// received progress preserved, then the proven finish recovers Done with
    /// the newest image.
    @MainActor func testQueueRunningPromotesMissedStartPreservingProgress() async throws {
        let model = try missedEventModel()
        defer { model.disconnect() }
        await model.generate()
        let submission = try await waitForSubmission()
        model.progressValue = 4
        model.progressMax = 20

        StubMissedEventStore.shared.setQueue(running: [], pending: [submission.promptId])
        try await Task.sleep(for: .milliseconds(400))
        XCTAssertEqual(model.runState, .queued)
        XCTAssertEqual(model.progressValue, 4)
        XCTAssertEqual(model.progressMax, 20)
        XCTAssertEqual(model.finishedRuns, 0)

        StubMissedEventStore.shared.setQueue(running: ["unrelated-run"], pending: [])
        try await Task.sleep(for: .milliseconds(400))
        XCTAssertEqual(model.runState, .queued)
        XCTAssertEqual(model.finishedRuns, 0)
        XCTAssertTrue(model.submittedPromptIds.contains(submission.promptId))

        StubMissedEventStore.shared.setQueue(running: [submission.promptId], pending: [])
        try await waitUntil { model.runState == .running }
        XCTAssertEqual(model.progressValue, 4)
        XCTAssertEqual(model.progressMax, 20)
        XCTAssertEqual(model.progressPromptId, submission.promptId)
        XCTAssertEqual(model.finishedRuns, 0)
        XCTAssertEqual(model.failedRuns, 0)
        XCTAssertTrue(model.submittedPromptIds.contains(submission.promptId))

        StubMissedEventStore.shared.setQueue(running: [], pending: [])
        StubMissedEventStore.shared.setHistory(submission.promptId, successEntryJSON(promptId: submission.promptId))
        try await waitUntil { model.runState == .done && model.finishedRuns == 1 }
        XCTAssertTrue(model.results.contains { $0.promptId == submission.promptId })
        XCTAssertNotNil(model.latestImage)
        XCTAssertTrue(model.submittedPromptIds.isEmpty)
    }
}

// MARK: - Saved graph and draft contract

/// Serves synthetic workflow files under /userdata (with optional per-file delay)
/// and captures every /prompt submission body for exact comparison.
private final class SavedGraphStubStore: @unchecked Sendable {
    static let shared = SavedGraphStubStore()
    private let lock = NSLock()
    private var files: [String: String] = [:]
    private var delays: [String: TimeInterval] = [:]
    private var submitted: [Data] = []

    var submittedBodies: [Data] { lock.lock(); defer { lock.unlock() }; return submitted }

    func reset(files: [String: String]) {
        lock.lock(); defer { lock.unlock() }
        self.files = files
        delays = [:]
        submitted = []
    }

    func setDelay(_ name: String, _ delay: TimeInterval) {
        lock.lock(); defer { lock.unlock() }
        delays[name] = delay
    }

    func clearSubmissions() {
        lock.lock(); defer { lock.unlock() }
        submitted = []
    }

    func recordSubmission(_ data: Data) {
        lock.lock(); defer { lock.unlock() }
        submitted.append(data)
    }

    func file(for url: URL) -> (body: String, delay: TimeInterval)? {
        lock.lock(); defer { lock.unlock() }
        let absolute = url.absoluteString
        guard let name = files.keys.first(where: { absolute.contains($0) }) else { return nil }
        return (files[name]!, delays[name] ?? 0)
    }
}

private final class SavedGraphStubURLProtocol: URLProtocol {
    override class func canInit(with request: URLRequest) -> Bool {
        guard let url = request.url else { return false }
        return url.path == "/prompt" || url.absoluteString.contains("/userdata")
    }

    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        guard let url = request.url else {
            client?.urlProtocol(self, didFailWithError: URLError(.badURL))
            return
        }
        if url.path == "/prompt" {
            var body = request.httpBody
            if body == nil, let stream = request.httpBodyStream {
                stream.open()
                var data = Data()
                var buffer = [UInt8](repeating: 0, count: 4096)
                while stream.hasBytesAvailable {
                    let count = stream.read(&buffer, maxLength: buffer.count)
                    if count <= 0 { break }
                    data.append(buffer, count: count)
                }
                stream.close()
                body = data
            }
            if let body { SavedGraphStubStore.shared.recordSubmission(body) }
            respond(status: 200, payload: #"{"prompt_id":"stub-saved","number":1,"node_errors":{}}"#)
            return
        }
        if let file = SavedGraphStubStore.shared.file(for: url) {
            if file.delay > 0 { Thread.sleep(forTimeInterval: file.delay) }
            respond(status: 200, payload: file.body)
        } else {
            respond(status: 404, payload: "{}")
        }
    }

    private func respond(status: Int, payload: String) {
        guard let url = request.url,
              let response = HTTPURLResponse(
                url: url, statusCode: status, httpVersion: nil,
                headerFields: ["Content-Type": "application/json"]) else {
            client?.urlProtocol(self, didFailWithError: URLError(.badServerResponse))
            return
        }
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(payload.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}

private func savedGraphFixtureJSON(_ prompt: Prompt) -> String {
    try! CanonicalJSON.serialize(promptJSON(prompt))
}

private func alphaPrompt() -> Prompt {
    [
        "1": PromptNode(classType: "CheckpointLoaderSimple", inputs: ["ckpt_name": .string("alpha-model.safetensors")]),
        "8": PromptNode(classType: "LoraLoader", inputs: [
            "model": .array([.string("1"), .number(0)]), "clip": .array([.string("1"), .number(1)]),
            "lora_name": .string("alpha-lora.safetensors"),
            "strength_model": .number(0.8), "strength_clip": .number(0.8),
        ]),
        "3": PromptNode(classType: "CLIPTextEncode", inputs: [
            "text": .string("masterpiece, best quality, alpha subject"),
            "clip": .array([.string("8"), .number(1)]),
        ]),
        "6": PromptNode(classType: "CLIPTextEncode", inputs: [
            "text": .string("alpha negative"),
            "clip": .array([.string("8"), .number(1)]),
        ]),
        "4": PromptNode(classType: "EmptyLatentImage", inputs: [
            "width": .number(832), "height": .number(1216), "batch_size": .number(1),
        ]),
        "5": PromptNode(classType: "KSampler", inputs: [
            "seed": .number(42), "steps": .number(28), "cfg": .number(5),
            "sampler_name": .string("dpmpp_2m"), "scheduler": .string("karras"),
            "model": .array([.string("8"), .number(0)]),
            "positive": .array([.string("3"), .number(0)]),
            "negative": .array([.string("6"), .number(0)]),
        ]),
        "9": PromptNode(classType: "SaveImage", inputs: [
            "filename_prefix": .string("alpha"),
            "images": .array([.string("5"), .number(0)]),
        ]),
    ]
}

/// Two sampler passes: a 10-step euler first pass and a 5-step er_sde second pass.
private func betaPrompt() -> Prompt {
    [
        "1": PromptNode(classType: "CheckpointLoaderSimple", inputs: ["ckpt_name": .string("beta-full.safetensors")]),
        "3": PromptNode(classType: "CLIPTextEncode", inputs: [
            "text": .string("@beta_style, beta subject"),
            "clip": .array([.string("1"), .number(1)]),
        ]),
        "6": PromptNode(classType: "CLIPTextEncode", inputs: [
            "text": .string("beta negative"),
            "clip": .array([.string("1"), .number(1)]),
        ]),
        "4": PromptNode(classType: "EmptyLatentImage", inputs: [
            "width": .number(1024), "height": .number(1024), "batch_size": .number(1),
        ]),
        "5": PromptNode(classType: "KSampler", inputs: [
            "seed": .number(777), "steps": .number(10), "cfg": .number(1),
            "sampler_name": .string("euler"), "scheduler": .string("simple"),
            "model": .array([.string("1"), .number(0)]),
            "positive": .array([.string("3"), .number(0)]),
            "negative": .array([.string("6"), .number(0)]),
        ]),
        "10": PromptNode(classType: "KSamplerAdvanced", inputs: [
            "noise_seed": .number(778), "steps": .number(5), "cfg": .number(1),
            "sampler_name": .string("er_sde"), "scheduler": .string("simple"),
            "model": .array([.string("1"), .number(0)]),
            "positive": .array([.string("3"), .number(0)]),
            "negative": .array([.string("6"), .number(0)]),
            "latent_image": .array([.string("5"), .number(0)]),
        ]),
        "9": PromptNode(classType: "SaveImage", inputs: [
            "filename_prefix": .string("beta"),
            "images": .array([.string("10"), .number(0)]),
        ]),
    ]
}

/// Split Krea graph: a 0.55 LoRA, an existing upscale pass, then a 0.375 resize.
private func gammaPrompt() -> Prompt {
    [
        "1": PromptNode(classType: "UNETLoader", inputs: [
            "unet_name": .string("krea2_turbo_fp8_scaled.safetensors"),
        ]),
        "8": PromptNode(classType: "LoraLoader", inputs: [
            "model": .array([.string("1"), .number(0)]), "clip": .array([.string("1"), .number(1)]),
            "lora_name": .string("krea-detail.safetensors"),
            "strength_model": .number(0.55), "strength_clip": .number(0.55),
        ]),
        "3": PromptNode(classType: "CLIPTextEncode", inputs: [
            "text": .string("score_9, krea subject"),
            "clip": .array([.string("8"), .number(1)]),
        ]),
        "6": PromptNode(classType: "CLIPTextEncode", inputs: [
            "text": .string("krea negative"),
            "clip": .array([.string("8"), .number(1)]),
        ]),
        "4": PromptNode(classType: "EmptyLatentImage", inputs: [
            "width": .number(1024), "height": .number(1536), "batch_size": .number(1),
        ]),
        "5": PromptNode(classType: "KSampler", inputs: [
            "seed": .number(1234), "steps": .number(8), "cfg": .number(1),
            "sampler_name": .string("euler"), "scheduler": .string("simple"),
            "model": .array([.string("8"), .number(0)]),
            "positive": .array([.string("3"), .number(0)]),
            "negative": .array([.string("6"), .number(0)]),
        ]),
        "7": PromptNode(classType: "VAEDecode", inputs: [
            "samples": .array([.string("5"), .number(0)]),
            "vae": .array([.string("1"), .number(2)]),
        ]),
        "11": PromptNode(classType: "ImageUpscaleWithModel", inputs: [
            "upscale_model_name": .string("esrgan.safetensors"),
            "image": .array([.string("7"), .number(0)]),
        ]),
        "12": PromptNode(classType: "ImageScaleBy", inputs: [
            "scale_method": .string("lanczos"), "scale_by": .number(0.375),
            "image": .array([.string("11"), .number(0)]),
        ]),
        "13": PromptNode(classType: "SaveImage", inputs: [
            "filename_prefix": .string("gamma"),
            "images": .array([.string("12"), .number(0)]),
        ]),
    ]
}

private func bigSeedPrompt() -> Prompt {
    var prompt = alphaPrompt()
    var sampler = prompt["5"]!
    sampler.inputs["seed"] = .largeUnsigned(9_007_199_254_740_993)
    prompt["5"] = sampler
    return prompt
}

/// An editor-format graph whose bypassed node and unmapped widgets make the
/// conversion partial, so exact replay must never be claimed for it.
private let partialEditorJSON = """
{"nodes":[
 {"id":1,"type":"CheckpointLoaderSimple","widgets_values":["partial.safetensors"]},
 {"id":3,"type":"CLIPTextEncode","widgets_values":["masterpiece, partial subject"]},
 {"id":5,"type":"KSampler","widgets_values":[42,"fixed",20,7,"euler","normal",1]},
 {"id":4,"type":"EmptyLatentImage","widgets_values":[512,512,1]},
 {"id":9,"type":"SaveImage","mode":4,"widgets_values":["partial"]}
],"links":[]}
"""

/// The Turbo hires lead: 10 steps, a 1.5x latent upscale, then 5 steps at denoise 0.4.
private func turboLeadPrompt(firstSampler: String = "euler", secondSampler: String = "euler") -> Prompt {
    func link(_ id: String) -> JSONValue { .array([.string(id), .number(0)]) }
    return [
        "71": PromptNode(classType: "CLIPLoader", inputs: ["clip_name": .string("qwen_3_06b_base.safetensors")]),
        "72": PromptNode(classType: "VAELoader", inputs: ["vae_name": .string("qwen_image_vae.safetensors")]),
        "74": PromptNode(classType: "EmptyLatentImage", inputs: ["width": .number(832), "height": .number(1216), "batch_size": .number(1)]),
        "75": PromptNode(classType: "CLIPTextEncode", inputs: ["clip": link("71"), "text": .string("neg")]),
        "76": PromptNode(classType: "KSampler", inputs: [
            "model": link("78"), "positive": link("77"), "negative": link("75"), "latent_image": link("74"),
            "seed": .number(11), "steps": .number(10), "cfg": .number(1),
            "sampler_name": .string(firstSampler), "scheduler": .string("simple"), "denoise": .number(1)]),
        "77": PromptNode(classType: "CLIPTextEncode", inputs: ["clip": link("71"), "text": .string("pos")]),
        "78": PromptNode(classType: "UNETLoader", inputs: ["unet_name": .string("One obsession_animaV5turbo.safetensors")]),
        "82": PromptNode(classType: "PreviewImage", inputs: ["images": link("93")]),
        "91": PromptNode(classType: "LatentUpscaleBy", inputs: ["samples": link("76"), "upscale_method": .string("bislerp"), "scale_by": .number(1.5)]),
        "92": PromptNode(classType: "KSampler", inputs: [
            "model": link("78"), "positive": link("77"), "negative": link("75"), "latent_image": link("91"),
            "seed": .number(11), "steps": .number(5), "cfg": .number(1),
            "sampler_name": .string(secondSampler), "scheduler": .string("simple"), "denoise": .number(0.4)]),
        "93": PromptNode(classType: "VAEDecode", inputs: ["samples": link("92"), "vae": link("72")]),
    ]
}

/// The aesthetic lead: one res_multistep pass at CFG 4 through a CFGOverride.
private func aestheticLeadPrompt(steps: Double = 28) -> Prompt {
    func link(_ id: String) -> JSONValue { .array([.string(id), .number(0)]) }
    return [
        "71": PromptNode(classType: "CLIPLoader", inputs: ["clip_name": .string("qwen_3_06b_base.safetensors")]),
        "72": PromptNode(classType: "VAELoader", inputs: ["vae_name": .string("qwen_image_vae.safetensors")]),
        "73": PromptNode(classType: "VAEDecode", inputs: ["samples": link("76"), "vae": link("72")]),
        "74": PromptNode(classType: "EmptyLatentImage", inputs: ["width": .number(832), "height": .number(1216), "batch_size": .number(1)]),
        "75": PromptNode(classType: "CLIPTextEncode", inputs: ["clip": link("71"), "text": .string("neg")]),
        "76": PromptNode(classType: "KSampler", inputs: [
            "model": link("85"), "positive": link("77"), "negative": link("75"), "latent_image": link("74"),
            "seed": .number(11), "steps": .number(steps), "cfg": .number(4),
            "sampler_name": .string("res_multistep"), "scheduler": .string("simple"), "denoise": .number(1)]),
        "77": PromptNode(classType: "CLIPTextEncode", inputs: ["clip": link("71"), "text": .string("pos")]),
        "78": PromptNode(classType: "UNETLoader", inputs: ["unet_name": .string("anima_aestheticV11.safetensors")]),
        "79": PromptNode(classType: "UpscaleModelLoader", inputs: ["model_name": .string("RealESRGAN_x4plus_anime_6B.pth")]),
        "80": PromptNode(classType: "ImageUpscaleWithModelBatched", inputs: ["upscale_model": link("79"), "images": link("73"), "downscale_ratio": .number(0.5)]),
        "82": PromptNode(classType: "PreviewImage", inputs: ["images": link("80")]),
        "85": PromptNode(classType: "CFGOverride", inputs: ["model": link("78"), "cfg": .number(1), "start_percent": .number(0.7), "end_percent": .number(1)]),
    ]
}

/// The Janima lead: 18 steps, a 1.54x latent upscale, 9 more, on separate CFGOverride paths.
private func janimaLeadPrompt(secondDenoise: Double = 0.45) -> Prompt {
    func link(_ id: String) -> JSONValue { .array([.string(id), .number(0)]) }
    return [
        "1": PromptNode(classType: "CLIPLoader", inputs: ["clip_name": .string("qwen_3_06b_base.safetensors")]),
        "2": PromptNode(classType: "VAELoader", inputs: ["vae_name": .string("qwen_image_vae.safetensors")]),
        "3": PromptNode(classType: "UNETLoader", inputs: ["unet_name": .string("anima_final_v2_bf16.safetensors")]),
        "4": PromptNode(classType: "LoraLoaderModelOnly", inputs: ["model": link("3"), "lora_name": .string("BunnySlop_ANI_v777.safetensors"), "strength_model": .number(0.8)]),
        "5": PromptNode(classType: "CLIPTextEncode", inputs: ["clip": link("1"), "text": .string("pos")]),
        "6": PromptNode(classType: "CLIPTextEncode", inputs: ["clip": link("1"), "text": .string("neg")]),
        "7": PromptNode(classType: "EmptyLatentImage", inputs: ["width": .number(832), "height": .number(1216), "batch_size": .number(1)]),
        "8": PromptNode(classType: "KSampler", inputs: [
            "model": link("14"), "positive": link("5"), "negative": link("6"), "latent_image": link("7"),
            "seed": .number(11), "steps": .number(18), "cfg": .number(4),
            "sampler_name": .string("res_multistep"), "scheduler": .string("simple"), "denoise": .number(1)]),
        "9": PromptNode(classType: "LatentUpscaleBy", inputs: ["samples": link("8"), "upscale_method": .string("bislerp"), "scale_by": .number(1.54)]),
        "10": PromptNode(classType: "KSampler", inputs: [
            "model": link("15"), "positive": link("5"), "negative": link("6"), "latent_image": link("9"),
            "seed": .number(11), "steps": .number(9), "cfg": .number(4),
            "sampler_name": .string("res_multistep"), "scheduler": .string("simple"), "denoise": .number(secondDenoise)]),
        "11": PromptNode(classType: "VAEDecode", inputs: ["samples": link("10"), "vae": link("2")]),
        "12": PromptNode(classType: "PreviewImage", inputs: ["images": link("11")]),
        "14": PromptNode(classType: "CFGOverride", inputs: ["model": link("4"), "cfg": .number(1), "start_percent": .number(0.55), "end_percent": .number(1)]),
        "15": PromptNode(classType: "CFGOverride", inputs: ["model": link("4"), "cfg": .number(1), "start_percent": .number(0.72), "end_percent": .number(1)]),
    ]
}

/// The Krea split lead: two advanced passes at step 2, SDA on the first, Manga on both.
private func kreaLeadPrompt(mangaStrength: Double = 0.55, batched: Bool = true) -> Prompt {
    func link(_ id: String) -> JSONValue { .array([.string(id), .number(0)]) }
    var prompt: Prompt = [
        "1": PromptNode(classType: "CLIPLoader", inputs: ["clip_name": .string("qwen3vl_4b_fp8_scaled.safetensors"), "type": .string("krea2")]),
        "2": PromptNode(classType: "VAELoader", inputs: ["vae_name": .string("qwen_image_vae.safetensors")]),
        "3": PromptNode(classType: "UNETLoader", inputs: ["unet_name": .string("sick_ollie_krea2_mxfp8.safetensors")]),
        "4": PromptNode(classType: "LoraLoaderModelOnly", inputs: ["model": link("3"), "lora_name": .string("anime-sketch-style-krea-krea-2-base-epoch-11.safetensors"), "strength_model": .number(mangaStrength)]),
        "5": PromptNode(classType: "CLIPTextEncode", inputs: ["clip": link("1"), "text": .string("pos")]),
        "6": PromptNode(classType: "CLIPTextEncode", inputs: ["clip": link("1"), "text": .string("")]),
        "7": PromptNode(classType: "EmptyLatentImage", inputs: ["width": .number(1248), "height": .number(840), "batch_size": .number(1)]),
        "8": PromptNode(classType: "KSamplerAdvanced", inputs: [
            "model": link("13"), "positive": link("5"), "negative": link("6"), "latent_image": link("7"),
            "noise_seed": .number(11), "steps": .number(8), "cfg": .number(1),
            "sampler_name": .string("euler"), "scheduler": .string("beta"),
            "start_at_step": .number(0), "end_at_step": .number(2),
            "add_noise": .string("enable"), "return_with_leftover_noise": .string("enable")]),
        "9": PromptNode(classType: "VAEDecode", inputs: ["samples": link("14"), "vae": link("2")]),
        "13": PromptNode(classType: "LoraLoaderModelOnly", inputs: ["model": link("4"), "lora_name": .string("krea2_turbo_sda_v1.0_comfy.safetensors"), "strength_model": .number(1)]),
        "14": PromptNode(classType: "KSamplerAdvanced", inputs: [
            "model": link("4"), "positive": link("5"), "negative": link("6"), "latent_image": link("8"),
            "noise_seed": .number(0), "steps": .number(8), "cfg": .number(1),
            "sampler_name": .string("euler"), "scheduler": .string("beta"),
            "start_at_step": .number(2), "end_at_step": .number(10000),
            "add_noise": .string("disable"), "return_with_leftover_noise": .string("disable")]),
    ]
    if batched {
        prompt["10"] = PromptNode(classType: "PreviewImage", inputs: ["images": link("12")])
        prompt["11"] = PromptNode(classType: "UpscaleModelLoader", inputs: ["model_name": .string("RealESRGAN_x4plus_anime_6B.pth")])
        prompt["12"] = PromptNode(classType: "ImageUpscaleWithModelBatched", inputs: ["upscale_model": link("11"), "images": link("9"), "downscale_ratio": .number(0.5)])
    } else {
        prompt["10"] = PromptNode(classType: "SaveImage", inputs: ["filename_prefix": .string("x"), "images": link("12")])
        prompt["11"] = PromptNode(classType: "ImageUpscaleWithModel", inputs: ["image": link("9"), "upscale_model_name": .string("esrgan.safetensors")])
        prompt["12"] = PromptNode(classType: "ImageScaleBy", inputs: ["image": link("11"), "upscale_method": .string("lanczos"), "scale_by": .number(0.375)])
    }
    return prompt
}

final class SavedGraphStateTests: XCTestCase {
    @MainActor private func makeModel() throws -> StudioModel {
        let configuration = URLSessionConfiguration.default
        configuration.protocolClasses = [SavedGraphStubURLProtocol.self]
        configuration.urlCache = nil
        let client = try ComfyClient(
            server: "http://127.0.0.1:9", session: URLSession(configuration: configuration))
        let model = StudioModel()
        var settings = Settings.default
        settings.notifyWhenDone = false
        model.settings = settings
        model.client = client
        model.connection = .connected
        model.workflowList = ["AlphaOne", "BetaTwo", "GammaKrea", "PartialConv", "BigSeed"]
        return model
    }

    @MainActor private func makeLoadedModel(
        _ files: [String: String], _ name: String
    ) async throws -> StudioModel {
        SavedGraphStubStore.shared.reset(files: files)
        let model = try makeModel()
        await model.loadWorkflow(name: name)
        XCTAssertEqual(model.workflowName, name)
        XCTAssertNil(model.pendingWorkflowName)
        return model
    }

    private func allFiles() -> [String: String] {
        [
            "AlphaOne": savedGraphFixtureJSON(alphaPrompt()),
            "BetaTwo": savedGraphFixtureJSON(betaPrompt()),
            "GammaKrea": savedGraphFixtureJSON(gammaPrompt()),
            "PartialConv": partialEditorJSON,
            "BigSeed": savedGraphFixtureJSON(bigSeedPrompt()),
        ]
    }

    @MainActor private func waitForWorkflow(_ model: StudioModel, _ name: String) async throws {
        for _ in 0..<200 {
            if model.workflowName == name, model.pendingWorkflowName == nil { return }
            try await Task.sleep(for: .milliseconds(25))
        }
        throw StubSyncError.timeout
    }

    private func submittedPrompt(at index: Int = 0) throws -> Prompt {
        let data = try XCTUnwrap(SavedGraphStubStore.shared.submittedBodies[safe: index])
        let object = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])
        let promptObject = try XCTUnwrap(object["prompt"] as? [String: Any])
        let value = try JSONDecoder().decode(
            JSONValue.self, from: JSONSerialization.data(withJSONObject: promptObject))
        return try PromptValidator.validate(value)
    }

    @MainActor private func setText(_ model: StudioModel, id: String, _ text: String) throws {
        let control = try XCTUnwrap(model.control(id: id))
        model.setValue(control: control, value: .string(text))
    }

    @MainActor func testRunAsSavedSubmitsUnchangedBaselineDespiteDraftEdits() async throws {
        let model = try await makeLoadedModel(allFiles(), "AlphaOne")
        XCTAssertTrue(model.hasSavedBaseline)
        XCTAssertTrue(model.canRunAsSaved)
        XCTAssertNil(model.runAsSavedDisabledReason)
        XCTAssertEqual(model.editedFieldsVsSaved, [])

        try setText(model, id: "3:text", "masterpiece, best quality, edited subject")
        try setText(model, id: "6:text", "edited negative")
        let width = try XCTUnwrap(model.control(id: "4:width"))
        model.setValue(control: width, value: .number(640))
        model.setLora(nodeId: "8", on: false)
        model.seedMode = .random
        model.settings.outputMode = .preview
        model.runCount = 4
        let draftBefore = model.workflow?.prompt
        let bypassBefore = model.workflow?.bypassed

        await model.runAsSaved()

        XCTAssertEqual(SavedGraphStubStore.shared.submittedBodies.count, 1, "exactly one saved run")
        XCTAssertEqual(try submittedPrompt(), PromptTransform.applyOutputMode(alphaPrompt(), mode: .preview, workflowName: ""))
        XCTAssertEqual(model.workflow?.prompt, draftBefore, "draft preserved")
        XCTAssertEqual(model.workflow?.bypassed, bypassBefore, "draft bypass preserved")
        XCTAssertEqual(model.workflow?.prompt["5"]?.inputs["seed"], .number(42), "draft seed untouched")
        XCTAssertEqual(model.settings.outputMode, .preview, "preferences preserved")
    }

    @MainActor func testRunAsSavedUnavailableWithoutBaselineOrExactConversion() async throws {
        SavedGraphStubStore.shared.reset(files: allFiles())
        let fresh = try makeModel()
        XCTAssertFalse(fresh.canRunAsSaved)
        XCTAssertTrue((fresh.savedGraphUnavailableReason ?? "").contains("loaded from the server"))
        XCTAssertFalse(fresh.resetDraftToSaved())
        await fresh.runAsSaved()
        XCTAssertEqual(SavedGraphStubStore.shared.submittedBodies.count, 0)

        let model = try await makeLoadedModel(allFiles(), "PartialConv")
        XCTAssertTrue(model.hasSavedBaseline)
        XCTAssertFalse(model.savedBaseline?.conversionIssues.isEmpty ?? true)
        XCTAssertFalse(model.canRunAsSaved)
        XCTAssertTrue((model.savedGraphUnavailableReason ?? "").contains("did not convert exactly"))
        XCTAssertTrue(model.canGenerate, "the draft of a converted workflow still runs")
        await model.runAsSaved()
        XCTAssertEqual(SavedGraphStubStore.shared.submittedBodies.count, 0)
        XCTAssertTrue((model.errorText ?? "").contains("convert exactly"))
    }

    @MainActor func testEditedFieldsAndResetRestoreBypasses() async throws {
        let model = try await makeLoadedModel(allFiles(), "AlphaOne")
        try setText(model, id: "3:text", "masterpiece, best quality, edited subject")
        try setText(model, id: "6:text", "edited negative")
        let ckpt = try XCTUnwrap(model.control(id: "1:ckpt_name"))
        model.setValue(control: ckpt, value: .string("other-model.safetensors"))
        let width = try XCTUnwrap(model.control(id: "4:width"))
        model.setValue(control: width, value: .number(640))
        model.setLora(nodeId: "8", on: false)

        XCTAssertEqual(model.editedFieldsVsSaved, ["Prompt", "Avoid", "Model", "Size", "LoRAs"])
        XCTAssertTrue(model.hasUnsavedEdits)
        let effective = try XCTUnwrap(model.effectiveNextRunSettings)
        XCTAssertNil(model.effectiveNextRunError)
        XCTAssertEqual(effective.model, "other-model.safetensors")
        XCTAssertEqual(effective.size, "640 × 1216")
        XCTAssertEqual(effective.negativeText, "edited negative")
        XCTAssertEqual(effective.loras, [], "a bypassed LoRA is not in the next run")
        XCTAssertEqual(effective.samplers, ["KSampler #5: dpmpp_2m, 28 steps, CFG 5, karras"])

        XCTAssertTrue(model.resetDraftToSaved())
        XCTAssertEqual(model.workflow?.prompt, alphaPrompt())
        XCTAssertEqual(model.workflow?.bypassed, [])
        XCTAssertEqual(model.editedFieldsVsSaved, [])
        XCTAssertFalse(model.hasUnsavedEdits)
        XCTAssertEqual(model.effectiveNextRunSettings?.loras, ["alpha-lora.safetensors @ 0.8"])
    }

    @MainActor func testSwitchCarriesOnlyEditedSubject() async throws {
        let model = try await makeLoadedModel(allFiles(), "AlphaOne")
        try setText(model, id: "3:text", "masterpiece, best quality, red fox")
        try setText(model, id: "6:text", "edited alpha negative")
        let ckpt = try XCTUnwrap(model.control(id: "1:ckpt_name"))
        model.setValue(control: ckpt, value: .string("other-model.safetensors"))
        let width = try XCTUnwrap(model.control(id: "4:width"))
        model.setValue(control: width, value: .number(640))
        model.setLora(nodeId: "8", on: false)

        model.switchWorkflow(to: "BetaTwo")
        try await waitForWorkflow(model, "BetaTwo")

        XCTAssertEqual(model.promptText, "@beta_style, red fox", "subject carries under the destination head")
        XCTAssertEqual(model.negativeText, "beta negative", "Avoid never carries")
        XCTAssertEqual(model.workflow?.prompt["1"]?.inputs["ckpt_name"], .string("beta-full.safetensors"))
        XCTAssertEqual(model.workflow?.prompt["4"]?.inputs["width"], .number(1024), "size edits never carry")
        XCTAssertEqual(model.workflow?.prompt["5"]?.inputs["steps"], .number(10), "sampler edits never carry")
        XCTAssertEqual(model.workflow?.bypassed, [], "bypass edits never carry")
        XCTAssertEqual(model.editedFieldsVsSaved, ["Prompt"])
    }

    @MainActor func testUntouchedSwitchLoadsDestinationAsSaved() async throws {
        let model = try await makeLoadedModel(allFiles(), "AlphaOne")
        model.switchWorkflow(to: "BetaTwo")
        try await waitForWorkflow(model, "BetaTwo")
        XCTAssertEqual(model.workflow?.prompt, betaPrompt())
        XCTAssertEqual(model.editedFieldsVsSaved, [])
        XCTAssertFalse(model.hasStashedDraft)

        // Re-selecting the active workflow must not clobber anything.
        try setText(model, id: "3:text", "@beta_style, kept subject")
        model.switchWorkflow(to: "BetaTwo")
        try await Task.sleep(for: .milliseconds(150))
        XCTAssertEqual(model.promptText, "@beta_style, kept subject")
        XCTAssertEqual(model.editedFieldsVsSaved, ["Prompt"])
    }

    @MainActor func testSwitchingBackPreservesDraftForExplicitRestore() async throws {
        let model = try await makeLoadedModel(allFiles(), "AlphaOne")
        try setText(model, id: "3:text", "masterpiece, best quality, blue whale")
        let width = try XCTUnwrap(model.control(id: "4:width"))
        model.setValue(control: width, value: .number(640))

        model.switchWorkflow(to: "BetaTwo")
        try await waitForWorkflow(model, "BetaTwo")
        model.switchWorkflow(to: "AlphaOne")
        try await waitForWorkflow(model, "AlphaOne")

        // Back on Alpha as saved, with the carried subject; the size edit waits in the stash.
        XCTAssertEqual(model.promptText, "masterpiece, best quality, blue whale")
        XCTAssertEqual(model.workflow?.prompt["4"]?.inputs["width"], .number(832))
        XCTAssertTrue(model.hasStashedDraft)
        XCTAssertTrue(model.restoreStashedDraft())
        XCTAssertEqual(model.workflow?.prompt["4"]?.inputs["width"], .number(640))
        XCTAssertFalse(model.hasStashedDraft)
        XCTAssertTrue(model.hasUnsavedEdits)
        XCTAssertFalse(model.restoreStashedDraft(), "the stash was consumed by restoring it")
    }

    @MainActor func testTypingDuringFlightCarriesLiveSubject() async throws {
        let model = try await makeLoadedModel(allFiles(), "BetaTwo")
        SavedGraphStubStore.shared.setDelay("AlphaOne", 0.7)
        model.switchWorkflow(to: "AlphaOne")
        try await Task.sleep(for: .milliseconds(150))
        try setText(model, id: "3:text", "@beta_style, typed late fox")

        try await waitForWorkflow(model, "AlphaOne")
        XCTAssertEqual(model.promptText, "masterpiece, best quality, typed late fox")
        XCTAssertEqual(model.negativeText, "alpha negative", "destination Avoid loads as saved")
    }

    @MainActor func testOutOfOrderLoadsNeverApplyStaleWorkflow() async throws {
        let model = try await makeLoadedModel(allFiles(), "AlphaOne")
        SavedGraphStubStore.shared.setDelay("BetaTwo", 0.8)
        SavedGraphStubStore.shared.setDelay("GammaKrea", 0.05)
        model.switchWorkflow(to: "BetaTwo")
        model.switchWorkflow(to: "GammaKrea")
        try await waitForWorkflow(model, "GammaKrea")
        // Let the slow Beta reply land; it must not apply over Gamma.
        try await Task.sleep(for: .seconds(1))
        XCTAssertEqual(model.workflowName, "GammaKrea")
        XCTAssertEqual(model.promptText, "score_9, krea subject")
        XCTAssertNil(model.pendingWorkflowName)
    }

    @MainActor func testLoadFailureSurfacesAndStaysOnCurrentWorkflow() async throws {
        let model = try await makeLoadedModel(allFiles(), "AlphaOne")
        model.switchWorkflow(to: "MissingOne")
        for _ in 0..<200 {
            if model.pendingWorkflowName == nil, model.errorText != nil { break }
            try await Task.sleep(for: .milliseconds(25))
        }
        XCTAssertEqual(model.workflowName, "AlphaOne")
        XCTAssertEqual(model.promptText, "masterpiece, best quality, alpha subject")
        XCTAssertTrue((model.errorText ?? "").contains("Couldn't load MissingOne"))
        XCTAssertTrue(model.canGenerate, "the current workflow still runs after a failed switch")
    }

    @MainActor func testModelChangeAloneLeavesBothSamplerPasses() async throws {
        let model = try await makeLoadedModel(allFiles(), "BetaTwo")
        let ckpt = try XCTUnwrap(model.control(id: "1:ckpt_name"))
        model.setValue(control: ckpt, value: .string("One obsession_animaV5turbo.safetensors"))

        XCTAssertEqual(model.workflow?.prompt["5"]?.inputs["steps"], .number(10))
        XCTAssertEqual(model.workflow?.prompt["5"]?.inputs["sampler_name"], .string("euler"))
        XCTAssertEqual(model.workflow?.prompt["10"]?.inputs["steps"], .number(5), "second pass untouched")
        XCTAssertEqual(model.workflow?.prompt["10"]?.inputs["sampler_name"], .string("er_sde"), "second pass untouched")
        XCTAssertEqual(model.workflow?.prompt["4"]?.inputs["width"], .number(1024))
        XCTAssertEqual(model.recommendedSamplingProfile, PromptTransform.animaTurboProfile)
        XCTAssertEqual(model.editedFieldsVsSaved, ["Model"], "recommending rewrites nothing")
    }

    @MainActor func testBypassFailurePreventsSubmissionAndUnwindsAutoBatch() async throws {
        SavedGraphStubStore.shared.reset(files: allFiles())
        let model = try makeModel()
        let prompt: Prompt = [
            "1": PromptNode(classType: "CheckpointLoaderSimple", inputs: ["ckpt_name": .string("m.safetensors")]),
            "8": PromptNode(classType: "LoraLoader", inputs: [
                "model": .array([.string("1"), .number(0)]),
                "lora_name": .string("x.safetensors"), "strength_model": .number(0.8),
            ]),
            "3": PromptNode(classType: "CLIPTextEncode", inputs: [
                "text": .string("subject"), "clip": .array([.string("8"), .number(1)]),
            ]),
            "5": PromptNode(classType: "KSampler", inputs: [
                "seed": .number(1), "steps": .number(10), "cfg": .number(1),
                "positive": .array([.string("3"), .number(0)]),
            ]),
        ]
        model.workflow = Workflow(
            id: "test", name: "AlphaOne", prompt: prompt,
            pinned: [], bypassed: ["8"], updated: Date(timeIntervalSince1970: 0), serverFile: nil)
        model.workflowName = "AlphaOne"
        model.controls = PromptTransform.controlsFor(prompt, definitions: [:])
        model.seedMode = .fixed
        model.runCount = 3
        model.auto = true

        await model.generate()

        XCTAssertEqual(SavedGraphStubStore.shared.submittedBodies.count, 0, "nothing submits")
        XCTAssertTrue((model.errorText ?? "").contains("Cannot bypass"), model.errorText ?? "")
        XCTAssertFalse(model.auto, "Auto unwinds when preparation fails")
        XCTAssertEqual(model.runState, .failed)
        XCTAssertNil(model.generateDisabledReason, "queued and submitting flags unwound")
        XCTAssertNil(model.effectiveNextRunSettings)
        XCTAssertTrue((model.effectiveNextRunError ?? "").contains("Cannot bypass"))

        model.setLora(nodeId: "8", on: true)
        await model.generate()
        XCTAssertEqual(SavedGraphStubStore.shared.submittedBodies.count, 3, "the fixed batch runs in full")
    }

    @MainActor func testGenerateRecordsEffectiveGraphWithActualSeeds() async throws {
        let model = try await makeLoadedModel(allFiles(), "AlphaOne")
        model.seedMode = .random
        await model.generate()

        let submitted = try submittedPrompt()
        let submittedSeed = try XCTUnwrap(submitted["5"]?.inputs["seed"])
        XCTAssertNotEqual(submittedSeed, .number(42), "random seed replaced the saved one")
        XCTAssertEqual(model.runningSnapshotPrompt, submitted, "snapshot is the submitted graph")
        XCTAssertEqual(model.nextRunChanges, [], "ordinary randomization is not an edit")

        let incremented = try await makeLoadedModel(allFiles(), "AlphaOne")
        incremented.seedMode = .increment
        incremented.runCount = 2
        await incremented.generate()
        XCTAssertEqual(try submittedPrompt()["5"]?.inputs["seed"], .number(42))
        XCTAssertEqual(try submittedPrompt(at: 1)["5"]?.inputs["seed"], .number(43))
        XCTAssertEqual(incremented.workflow?.prompt["5"]?.inputs["seed"], .number(44), "draft advances past the batch")
        XCTAssertEqual(incremented.runningSnapshotPrompt?["5"]?.inputs["seed"], .number(42))
    }

    @MainActor func testLargeSeedStaysExactAndPrecisionRiskIsGuarded() async throws {
        XCTAssertFalse(PromptTransform.seedPrecisionRisk(.largeUnsigned(9_007_199_254_740_993)))
        XCTAssertTrue(PromptTransform.seedPrecisionRisk(.number(9_007_199_254_740_992)))
        XCTAssertTrue(PromptTransform.seedPrecisionRisk(.number(42.5)))
        XCTAssertFalse(PromptTransform.seedPrecisionRisk(.number(42)))

        let model = try await makeLoadedModel(allFiles(), "BigSeed")
        XCTAssertEqual(
            model.savedBaseline?.prompt["5"]?.inputs["seed"],
            .largeUnsigned(9_007_199_254_740_993), "the wire value decodes exactly")
        XCTAssertTrue(model.canRunAsSaved)
        model.seedMode = .random
        await model.runAsSaved()
        XCTAssertEqual(
            try submittedPrompt()["5"]?.inputs["seed"], .largeUnsigned(9_007_199_254_740_993))
        let body = try XCTUnwrap(
            SavedGraphStubStore.shared.submittedBodies[safe: 0].flatMap { String(data: $0, encoding: .utf8) })
        XCTAssertTrue(body.contains("9007199254740993"), "exact digits on the wire")
    }

    @MainActor func testKreaRunAsSavedPreservesLoraUpscaleAndResize() async throws {
        let model = try await makeLoadedModel(allFiles(), "GammaKrea")
        XCTAssertEqual(model.savedBaseline?.prompt["8"]?.inputs["strength_model"], .number(0.55))
        model.setLora(nodeId: "8", on: false)
        model.seedMode = .random
        model.settings.outputMode = .save

        await model.runAsSaved()
        let saved = try submittedPrompt()
        XCTAssertEqual(saved, PromptTransform.applyOutputMode(gammaPrompt(), mode: .preview, workflowName: ""))
        XCTAssertEqual(saved["8"]?.inputs["strength_model"], .number(0.55))
        XCTAssertEqual(saved["11"]?.classType, "ImageUpscaleWithModel")
        XCTAssertEqual(saved["12"]?.inputs["scale_by"], .number(0.375))
        XCTAssertEqual(saved["13"]?.classType, "PreviewImage")

        SavedGraphStubStore.shared.clearSubmissions()
        await model.generate()
        let draft = try submittedPrompt()
        XCTAssertNil(draft["8"], "the draft bypass still applies to a normal Generate")
        XCTAssertEqual(draft["12"]?.inputs["scale_by"], .number(0.375), "the resize stays in the draft graph too")
    }

    @MainActor func testPresetChoiceAppliesThroughSubmissionAndResets() async throws {
        var files = allFiles()
        files["TurboHires"] = savedGraphFixtureJSON(turboLeadPrompt())
        let model = try await makeLoadedModel(files, "TurboHires")

        // Discovery alone applies nothing.
        XCTAssertEqual(model.workflow?.prompt, turboLeadPrompt())
        XCTAssertEqual(model.editedFieldsVsSaved, [])
        let choices = model.presetChoices
        XCTAssertEqual(choices.map(\.id), ["turbo-er_sde", "turbo-euler_ancestral"])
        XCTAssertEqual(choices[0].label, "Set both samplers to er_sde (now euler)")
        XCTAssertFalse(choices[0].selected)
        XCTAssertFalse(choices[1].selected)

        XCTAssertTrue(model.applyPresetChoice(id: "turbo-er_sde"))
        XCTAssertEqual(model.workflow?.prompt["76"]?.inputs["sampler_name"], .string("er_sde"))
        XCTAssertEqual(model.workflow?.prompt["92"]?.inputs["sampler_name"], .string("er_sde"))
        XCTAssertEqual(model.workflow?.prompt["92"]?.inputs["steps"], .number(5), "only the sampler_name changes")
        XCTAssertTrue(model.editedFieldsVsSaved.contains("Settings"), "\(model.editedFieldsVsSaved)")
        XCTAssertTrue(model.presetChoices[0].selected)
        XCTAssertTrue(model.applyPresetChoice(id: "turbo-er_sde"), "tapping the live choice is a no-op success")

        model.seedMode = .fixed
        await model.generate()
        let submitted = try submittedPrompt()
        XCTAssertEqual(submitted["76"]?.inputs["sampler_name"], .string("er_sde"), "submission prep carries the choice")
        XCTAssertEqual(submitted["92"]?.inputs["sampler_name"], .string("er_sde"))

        // Stale: first pass steps moved off the lead.
        let steps = try XCTUnwrap(model.control(id: "76:steps"))
        model.setValue(control: steps, value: .number(12))
        XCTAssertTrue(model.presetChoices.isEmpty)
        XCTAssertFalse(model.applyPresetChoice(id: "turbo-euler_ancestral"))
        XCTAssertTrue((model.errorText ?? "").contains("no longer fits"), model.errorText ?? "")
        XCTAssertEqual(model.workflow?.prompt["76"]?.inputs["sampler_name"], .string("er_sde"), "a refused tap changes nothing")
        model.setValue(control: steps, value: .number(10))

        // Disabled second pass.
        model.workflow?.bypassed = ["92"]
        XCTAssertTrue(model.presetChoices.isEmpty)
        XCTAssertFalse(model.applyPresetChoice(id: "turbo-euler_ancestral"))
        model.workflow?.bypassed = []

        // Reset restores the baseline choice entirely.
        XCTAssertTrue(model.resetDraftToSaved())
        XCTAssertEqual(model.workflow?.prompt, turboLeadPrompt())
        XCTAssertEqual(model.editedFieldsVsSaved, [])
        XCTAssertEqual(model.presetChoices[0].label, "Set both samplers to er_sde (now euler)")
    }

    @MainActor func testPresetStashSurvivesUntouchedRevisitAndReplayStopsAuto() async throws {
        var files = allFiles()
        files["TurboHires"] = savedGraphFixtureJSON(turboLeadPrompt())
        let model = try await makeLoadedModel(files, "TurboHires")
        XCTAssertTrue(model.applyPresetChoice(id: "turbo-er_sde"))

        model.switchWorkflow(to: "BetaTwo")
        try await waitForWorkflow(model, "BetaTwo")
        model.switchWorkflow(to: "TurboHires")
        try await waitForWorkflow(model, "TurboHires")
        XCTAssertEqual(model.workflow?.prompt["76"]?.inputs["sampler_name"], .string("euler"), "back as saved")
        XCTAssertTrue(model.hasStashedDraft)

        // Passing through untouched must not destroy the earlier stash.
        model.switchWorkflow(to: "BetaTwo")
        try await waitForWorkflow(model, "BetaTwo")
        model.switchWorkflow(to: "TurboHires")
        try await waitForWorkflow(model, "TurboHires")
        XCTAssertTrue(model.hasStashedDraft, "the untouched revisit kept the stash")
        XCTAssertTrue(model.restoreStashedDraft())
        XCTAssertEqual(model.workflow?.prompt["76"]?.inputs["sampler_name"], .string("er_sde"))
        XCTAssertEqual(model.savedBaseline?.prompt["76"]?.inputs["sampler_name"], .string("euler"), "the baseline never moves")

        // Exact replay submits the saved graph and cannot trigger Auto.
        model.auto = true
        await model.runAsSaved()
        XCTAssertEqual(try submittedPrompt(), PromptTransform.applyOutputMode(turboLeadPrompt(), mode: .preview, workflowName: ""))
        XCTAssertFalse(model.auto, "exact replay turns Auto off")
        XCTAssertEqual(model.workflow?.prompt["76"]?.inputs["sampler_name"], .string("er_sde"), "the draft keeps its choice")
    }

    func testPresetMatchingForAestheticJanimaAndKreaLeads() {
        let aesthetic = aestheticLeadPrompt()
        XCTAssertEqual(
            PromptTransform.presetChoices(prompt: aesthetic, bypassed: []).map { [$0.id, $0.label, "\($0.selected)"] },
            [["aesthetic-steps-24", "Set steps to 24 (now 28)", "false"],
             ["aesthetic-steps-28", "Set steps to 28", "true"]])
        let aestheticOut = PromptTransform.applyPreset(prompt: aesthetic, bypassed: [], id: "aesthetic-steps-24")
        XCTAssertEqual(aestheticOut?["76"]?.inputs["steps"], .number(24))
        XCTAssertEqual(aestheticOut?["85"]?.inputs, aesthetic["85"]?.inputs, "CFGOverride untouched")

        let janima = janimaLeadPrompt()
        XCTAssertEqual(PromptTransform.presetChoices(prompt: janima, bypassed: []).first?.label,
                       "Set second denoise to 0.35 (now 0.45)")
        let janimaOut = PromptTransform.applyPreset(prompt: janima, bypassed: [], id: "janima-denoise-035")
        XCTAssertEqual(janimaOut?["10"]?.inputs["denoise"], .number(0.35))
        XCTAssertEqual(janimaOut?["8"]?.inputs, janima["8"]?.inputs, "first pass untouched")
        XCTAssertEqual(janimaOut?["14"]?.inputs, janima["14"]?.inputs)
        XCTAssertEqual(janimaOut?["15"]?.inputs, janima["15"]?.inputs)

        for batched in [true, false] {
            let krea = kreaLeadPrompt(mangaStrength: 1.0, batched: batched)
            XCTAssertEqual(PromptTransform.presetChoices(prompt: krea, bypassed: []).map(\.label),
                           ["Set Manga LoRA strength to 0.30 (now 1)", "Set Manga LoRA strength to 0.55 (now 1)"],
                           "batched=\(batched)")
            let kreaOut = PromptTransform.applyPreset(prompt: krea, bypassed: [], id: "krea-manga-030")
            XCTAssertEqual(kreaOut?["4"]?.inputs["strength_model"], .number(0.3), "batched=\(batched)")
            XCTAssertEqual(kreaOut?["13"]?.inputs, krea["13"]?.inputs, "SDA preserved")
        }
        let current = kreaLeadPrompt()
        XCTAssertTrue(PromptTransform.presetChoices(prompt: current, bypassed: [])[1].selected)
    }

    func testPresetRejectionsCoverUnknownStaleAndAmbiguousGraphs() {
        // Unknown checkpoint.
        var unknown = turboLeadPrompt()
        unknown["78"] = PromptNode(classType: "UNETLoader", inputs: ["unet_name": .string("other.safetensors")])
        XCTAssertTrue(PromptTransform.presetChoices(prompt: unknown, bypassed: []).isEmpty)
        XCTAssertNil(PromptTransform.applyPreset(prompt: unknown, bypassed: [], id: "turbo-er_sde"))
        // Unknown choice id on a matching graph.
        XCTAssertNil(PromptTransform.applyPreset(prompt: turboLeadPrompt(), bypassed: [], id: "turbo-nope"))
        // Krea with no upscale pass.
        var noUpscale = kreaLeadPrompt()
        noUpscale["10"] = PromptNode(classType: "PreviewImage", inputs: ["images": .array([.string("9"), .number(0)])])
        XCTAssertTrue(PromptTransform.presetChoices(prompt: noUpscale, bypassed: []).isEmpty)
        // Krea first pass bypassing SDA.
        var noSda = kreaLeadPrompt()
        noSda["8"] = PromptNode(classType: "KSamplerAdvanced", inputs: [
            "model": .array([.string("4"), .number(0)]),
            "positive": .array([.string("5"), .number(0)]), "negative": .array([.string("6"), .number(0)]),
            "latent_image": .array([.string("7"), .number(0)]), "noise_seed": .number(11),
            "steps": .number(8), "cfg": .number(1), "sampler_name": .string("euler"), "scheduler": .string("beta"),
            "start_at_step": .number(0), "end_at_step": .number(2),
            "add_noise": .string("enable"), "return_with_leftover_noise": .string("enable")])
        XCTAssertTrue(PromptTransform.presetChoices(prompt: noSda, bypassed: []).isEmpty)
        // Janima on one shared CFGOverride instead of separate paths.
        var shared = janimaLeadPrompt()
        var second = shared["10"]!
        second.inputs["model"] = .array([.string("14"), .number(0)])
        shared["10"] = second
        XCTAssertTrue(PromptTransform.presetChoices(prompt: shared, bypassed: []).isEmpty)
        // Aesthetic without its CFGOverride.
        var bare = aestheticLeadPrompt()
        var sampler = bare["76"]!
        sampler.inputs["model"] = .array([.string("78"), .number(0)])
        bare["76"] = sampler
        XCTAssertTrue(PromptTransform.presetChoices(prompt: bare, bypassed: []).isEmpty)
        // Discovery changes nothing.
        let prompt = turboLeadPrompt()
        _ = PromptTransform.presetChoices(prompt: prompt, bypassed: [])
        XCTAssertEqual(prompt, turboLeadPrompt())
    }

    func testPresetVerifiedValuesAndRoutesAreRequired() {
        func set(_ prompt: inout Prompt, _ id: String, _ key: String, _ value: JSONValue) {
            var node = prompt[id]!
            node.inputs[key] = value
            prompt[id] = node
        }
        func link(_ id: String) -> JSONValue { .array([.string(id), .number(0)]) }

        // Hires latent upscale must be bislerp, on both hires leads.
        var turbo = turboLeadPrompt()
        set(&turbo, "91", "upscale_method", .string("lanczos"))
        XCTAssertTrue(PromptTransform.presetChoices(prompt: turbo, bypassed: []).isEmpty, "turbo non-bislerp")
        var janimaBislerp = janimaLeadPrompt()
        set(&janimaBislerp, "9", "upscale_method", .string("nearest"))
        XCTAssertTrue(PromptTransform.presetChoices(prompt: janimaBislerp, bypassed: []).isEmpty, "janima non-bislerp")

        // The aesthetic override must run cfg 1 from 0.70 to 1.
        for (key, value) in [("cfg", JSONValue.number(2)), ("start_percent", .number(0.55)), ("end_percent", .number(0.9))] {
            var aesthetic = aestheticLeadPrompt()
            set(&aesthetic, "85", key, value)
            XCTAssertTrue(PromptTransform.presetChoices(prompt: aesthetic, bypassed: []).isEmpty, "aesthetic override \(key)")
            XCTAssertNil(PromptTransform.applyPreset(prompt: aesthetic, bypassed: [], id: "aesthetic-steps-24"))
        }

        // The Janima first sampler must be res_multistep.
        var janimaSampler = janimaLeadPrompt()
        set(&janimaSampler, "8", "sampler_name", .string("euler"))
        XCTAssertTrue(PromptTransform.presetChoices(prompt: janimaSampler, bypassed: []).isEmpty, "janima first sampler")

        // Janima overrides must be cfg 1, first from 0.55, second from 0.72, both to 1.
        for (id, key, value) in [
            ("14", "cfg", JSONValue.number(4)), ("14", "start_percent", .number(0.72)), ("14", "end_percent", .number(0.9)),
            ("15", "cfg", .number(4)), ("15", "start_percent", .number(0.55)), ("15", "end_percent", .number(0.9)),
        ] {
            var janima = janimaLeadPrompt()
            set(&janima, id, key, value)
            XCTAssertTrue(PromptTransform.presetChoices(prompt: janima, bypassed: []).isEmpty, "janima override \(id) \(key)")
        }

        // Krea SDA must be enabled at strength 1.
        var kreaStrength = kreaLeadPrompt()
        set(&kreaStrength, "13", "strength_model", .number(0.5))
        XCTAssertTrue(PromptTransform.presetChoices(prompt: kreaStrength, bypassed: []).isEmpty, "krea sda strength")
        XCTAssertNil(PromptTransform.applyPreset(prompt: kreaStrength, bypassed: [], id: "krea-manga-030"))

        // Krea SDA must feed the first pass only, never the second.
        var kreaSecond = kreaLeadPrompt()
        set(&kreaSecond, "14", "model", link("13"))
        XCTAssertTrue(PromptTransform.presetChoices(prompt: kreaSecond, bypassed: []).isEmpty, "krea sda on second pass")

        // A bypassed decode on the output route refuses the lead.
        XCTAssertTrue(PromptTransform.presetChoices(prompt: turboLeadPrompt(), bypassed: ["93"]).isEmpty, "turbo bypassed decode")
        XCTAssertNil(PromptTransform.applyPreset(prompt: turboLeadPrompt(), bypassed: ["93"], id: "turbo-er_sde"))
        XCTAssertTrue(PromptTransform.presetChoices(prompt: aestheticLeadPrompt(), bypassed: ["73"]).isEmpty, "aesthetic bypassed decode")

        // A bypassed SDA refuses Krea even though the links stay.
        XCTAssertTrue(PromptTransform.presetChoices(prompt: kreaLeadPrompt(), bypassed: ["13"]).isEmpty, "krea bypassed sda")
    }
    @MainActor func testEffectiveSummaryPrefersCheckpointAndShowsDenoiseRanges() {
        let turbo = StudioModel.effectiveSettings(from: turboLeadPrompt(), seedMode: .fixed)
        XCTAssertEqual(turbo.model, "One obsession_animaV5turbo.safetensors")
        XCTAssertTrue(turbo.samplers.contains { $0.contains("denoise 0.4") }, "\(turbo.samplers)")
        XCTAssertTrue(turbo.samplers.contains { $0.contains("denoise 1") }, "\(turbo.samplers)")

        var krea = kreaLeadPrompt()
        // Put the upscale loader first by node order: the checkpoint still wins.
        krea["0"] = krea.removeValue(forKey: "11")
        var batched = krea["12"]!
        batched.inputs["upscale_model"] = .array([.string("0"), .number(0)])
        krea["12"] = batched
        let summary = StudioModel.effectiveSettings(from: krea, seedMode: .fixed)
        XCTAssertEqual(summary.model, "sick_ollie_krea2_mxfp8.safetensors")
        XCTAssertTrue(summary.samplers.contains { $0.contains("at steps 0-2") }, "\(summary.samplers)")
        XCTAssertTrue(summary.samplers.contains { $0.contains("at steps 2-10000") }, "\(summary.samplers)")
    }
}

/// `/object_info` decoding is per node, mirroring `parse_node_definitions` on desktop:
/// nested combo outputs become COMBO in place, one bad entry never hides its valid
/// neighbors, and a node that is not an object at all is skipped on its own.
final class ObjectInfoDecodeTests: XCTestCase {
    private func jsonValue(_ text: String) throws -> JSONValue {
        try JSONDecoder().decode(JSONValue.self, from: Data(text.utf8))
    }

    func testParseNormalizesNestedComboOutputsAndSkipsOnlyTheBrokenNode() throws {
        let value = try jsonValue("""
        {
          "KSampler": {"input": {"required": {"seed": ["INT"]}}, "output": ["LATENT"], "output_node": false},
          "Context Big (rgthree)": {
            "input": {"required": {}},
            "output": ["MODEL", [], ["euler", "simple"], "INT", 42, null],
            "output_name": [["CONTEXT"]]
          },
          "ImpactSchedulerAdapter": {
            "input": {"required": {"scheduler": [["normal", "karras"]]}, "optional": null},
            "output": [["normal", "karras"]],
            "output_name": [["normal", "karras"]],
            "display_name": null,
            "input_order": {"required": ["scheduler"], "optional": null}
          },
          "SingletonOutput": {"output": "IMAGE", "output_node": 1},
          "OddOutputNode": {"output_node": "yes"},
          "Broken": "not a node"
        }
        """)
        let (definitions, skipped) = NodeDefinition.parseDefinitions(value)
        XCTAssertEqual(skipped, 1)
        XCTAssertEqual(Set(definitions.keys), ["KSampler", "Context Big (rgthree)", "ImpactSchedulerAdapter", "SingletonOutput", "OddOutputNode"])
        XCTAssertEqual(definitions["KSampler"]?.output, ["LATENT"])
        XCTAssertEqual(definitions["KSampler"]?.input?.required?["seed"]?.first?.stringValue, "INT")
        // Every non-string slot becomes COMBO at its own index; string slots stay put.
        XCTAssertEqual(
            definitions["Context Big (rgthree)"]?.output,
            ["MODEL", "COMBO", "COMBO", "INT", "COMBO", "COMBO"])
        XCTAssertEqual(definitions["ImpactSchedulerAdapter"]?.output, ["COMBO"])
        XCTAssertEqual(definitions["ImpactSchedulerAdapter"]?.input?.required?.keys.sorted(), ["scheduler"])
        XCTAssertEqual(definitions["ImpactSchedulerAdapter"]?.inputOrder?["required"], ["scheduler"])
        XCTAssertNil(definitions["ImpactSchedulerAdapter"]?.inputOrder?["optional"])
        XCTAssertEqual(definitions["SingletonOutput"]?.output, ["IMAGE"])
        XCTAssertEqual(definitions["SingletonOutput"]?.outputNode, true)
        XCTAssertEqual(definitions["OddOutputNode"]?.outputNode, false)
    }

    func testParseDropsOnlyTheInvalidInputNeighbors() throws {
        let value = try jsonValue("""
        {
          "Mixed": {
            "input": {
              "required": {
                "scale_by": ["FLOAT", {"default": 0.375}],
                "bad": "INT",
                "method": [["area", "bicubic"]]
              },
              "optional": {"opt_bad": 42, "opt_good": ["FLOAT"]}
            },
            "input_order": {"required": ["scale_by", "bad", "method", 9], "optional": "oops"},
            "output": ["IMAGE", ["nearest", "area"]]
          }
        }
        """)
        let (definitions, skipped) = NodeDefinition.parseDefinitions(value)
        XCTAssertEqual(skipped, 0)
        let mixed = try XCTUnwrap(definitions["Mixed"])
        XCTAssertEqual(Set((mixed.input?.required ?? [:]).keys), ["scale_by", "method"])
        XCTAssertEqual(mixed.input?.required?["scale_by"]?[1].objectValue?["default"]?.numberValue, 0.375)
        XCTAssertEqual(mixed.input?.required?["method"]?.first?.arrayValue?.compactMap(\.stringValue), ["area", "bicubic"])
        XCTAssertEqual(Set((mixed.input?.optional ?? [:]).keys), ["opt_good"])
        XCTAssertEqual(mixed.inputOrder?["required"], ["scale_by", "bad", "method"])
        XCTAssertNil(mixed.inputOrder?["optional"])
        XCTAssertEqual(mixed.output, ["IMAGE", "COMBO"])
    }

    /// An ImageScaleBy whose saved values exist only as named widgets reaches no
    /// input without a definition to map them, so the conversion must report issues
    /// instead of letting the saved graph claim exactness. With a definition and the
    /// positional array, the same values map exactly and no issue is raised.
    func testEditorConversionRefusesExactnessWhenNamedWidgetValuesDrop() throws {
        let definitionsValue = try jsonValue("""
        {"ImageScaleBy": {"input": {"required": {
            "image": ["IMAGE"],
            "upscale_method": [["nearest-exact", "bilinear", "area", "bicubic", "lanczos"]],
            "scale_by": ["FLOAT", {"default": 1.0, "step": 0.01}]
          }}, "input_order": {"required": ["image", "upscale_method", "scale_by"]}, "output": ["IMAGE"]}}
        """)
        let definitions = NodeDefinition.parseDefinitions(definitionsValue).definitions

        func graph(namedOnly: Bool) throws -> JSONValue {
            let widgets = namedOnly ? "" : #""widgets_values": ["area", 0.5],"#
            return try jsonValue("""
            {"nodes": [
              {"id": 8, "type": "VAEDecode", "inputs": [{"name": "samples", "link": null}]},
              {"id": 87, "type": "ImageScaleBy",
               "inputs": [{"name": "image", "link": 17}],
               \(widgets)
               "widgets_values_named": {"upscale_method": "area", "scale_by": 0.5}}
            ], "links": [[17, 8, 0, 87, 0, "IMAGE"]]}
            """)
        }

        let namedOnly = try XCTUnwrap(EditorGraphConverter.isEditorGraph(graph(namedOnly: true)))
        let dropped = EditorGraphConverter.convert(namedOnly, definitions: [:])
        XCTAssertEqual(dropped.prompt["87"]?.inputs.keys.sorted(), ["image"])
        XCTAssertTrue(dropped.issues.contains { $0.contains("saved widget value upscale_method could not be mapped") }, "\(dropped.issues)")
        XCTAssertTrue(dropped.issues.contains { $0.contains("saved widget value scale_by could not be mapped") }, "\(dropped.issues)")

        let positional = try XCTUnwrap(EditorGraphConverter.isEditorGraph(graph(namedOnly: false)))
        let mapped = EditorGraphConverter.convert(positional, definitions: definitions)
        XCTAssertEqual(mapped.issues, [], "\(mapped.issues)")
        XCTAssertEqual(mapped.prompt["87"]?.inputs["upscale_method"]?.stringValue, "area")
        XCTAssertEqual(mapped.prompt["87"]?.inputs["scale_by"]?.numberValue, 0.5)
        XCTAssertEqual(mapped.prompt["87"]?.inputs["image"], .array([.string("8"), .number(0)]))
    }
}
