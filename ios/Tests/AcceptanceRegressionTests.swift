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

/// Regression coverage for the confirmed acceptance blockers: workflow-switch keeping,
/// Auto eligibility across the typing pause, cancelled asset fetches, and viewer paging.
final class AcceptanceRegressionTests: XCTestCase {

    // MARK: Workflow keep decision (delayed and out-of-order switches)

    @MainActor func testKeepDecisionWithoutEditsKeepsCapturedDraft() {
        let decision = StudioModel.workflowKeepDecision(
            capturedPrompt: "alpine lake", capturedNegative: "blurry",
            livePrompt: "alpine lake", liveNegative: "blurry",
            editedDuringFlight: false, newHasNegative: true)
        XCTAssertEqual(decision.promptToApply, "alpine lake")
        XCTAssertEqual(decision.avoidToApply, "blurry")
        XCTAssertNil(decision.avoidToStore)
    }

    @MainActor func testKeepDecisionEmptyDraftTakesWorkflowPrompt() {
        let decision = StudioModel.workflowKeepDecision(
            capturedPrompt: "", capturedNegative: "",
            livePrompt: "", liveNegative: "",
            editedDuringFlight: false, newHasNegative: true)
        XCTAssertNil(decision.promptToApply)
        XCTAssertNil(decision.avoidToApply)
    }

    @MainActor func testKeepDecisionEditsDuringFlightWinIncludingClear() {
        // Typed more while the file was in flight: the live text wins.
        let typed = StudioModel.workflowKeepDecision(
            capturedPrompt: "alpine", capturedNegative: "blurry",
            livePrompt: "alpine lake at dusk", liveNegative: "blurry, text",
            editedDuringFlight: true, newHasNegative: true)
        XCTAssertEqual(typed.promptToApply, "alpine lake at dusk")
        XCTAssertEqual(typed.avoidToApply, "blurry, text")
        // Cleared on purpose during the flight: empty applies, no workflow prompt returns.
        let cleared = StudioModel.workflowKeepDecision(
            capturedPrompt: "alpine", capturedNegative: "blurry",
            livePrompt: "", liveNegative: "",
            editedDuringFlight: true, newHasNegative: true)
        XCTAssertEqual(cleared.promptToApply, "")
        XCTAssertEqual(cleared.avoidToApply, "")
    }

    @MainActor func testKeepDecisionAvoidStoredWhenNewWorkflowHasNoField() {
        let decision = StudioModel.workflowKeepDecision(
            capturedPrompt: "alpine lake", capturedNegative: "blurry",
            livePrompt: "alpine lake", liveNegative: "blurry",
            editedDuringFlight: false, newHasNegative: false)
        XCTAssertEqual(decision.promptToApply, "alpine lake")
        XCTAssertNil(decision.avoidToApply)
        XCTAssertEqual(decision.avoidToStore, "blurry")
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

    /// Swapping the UNET file to Anima Turbo sets the sampler nodes fed by
    /// the loader to 10 steps, CFG 1, euler and simple. Swapping back to a
    /// full model restores the replaced values, unless a value was edited
    /// by hand in between.
    @MainActor
    func testTurboModelSwapSetsSamplingRestoresAndRespectsHandEdits() {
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
        XCTAssertEqual(input("steps"), .number(10), "Turbo steps")
        XCTAssertEqual(input("cfg"), .number(1), "Turbo CFG")
        XCTAssertEqual(input("sampler_name"), .string("euler"), "Turbo sampler")
        XCTAssertEqual(input("scheduler"), .string("simple"), "Turbo scheduler")

        setModel("anima-base-v1.0.safetensors")
        XCTAssertEqual(input("steps"), .number(30), "steps restored")
        XCTAssertEqual(input("cfg"), .number(4), "CFG restored")
        XCTAssertEqual(input("sampler_name"), .string("dpmpp_2m"), "sampler restored")
        XCTAssertEqual(input("scheduler"), .string("karras"), "scheduler restored")

        setModel("Anima-Turbo-v1.1.safetensors")
        let steps = try! XCTUnwrap(model.control(id: "7:steps"))
        model.setValue(control: steps, value: .number(20))
        setModel("anima-base-v1.0.safetensors")
        XCTAssertEqual(input("steps"), .number(20), "hand edit kept")
        XCTAssertEqual(input("cfg"), .number(4), "untouched CFG still restored")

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
            queuePending: [QueueItem(number: 1, promptId: "cancelled-run-1", prompt: [:], extra: [:])]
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
}
