import XCTest
@testable import ComfyStudio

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
}
