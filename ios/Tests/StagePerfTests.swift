import SwiftUI
import UIKit
import XCTest
@testable import ComfyStudio

/// Hosts the real StageView for the layout measure below.
private struct HostedStageFixture: View {
    var model: StudioModel
    @Namespace private var zoom

    var body: some View {
        StageView(model: model, zoom: zoom, narrow: true, onOpenNewest: {}, onOpen: { _ in })
    }
}

/// Fixture checks for the redesign (brief 10.3, iOS): the stage state mapping over a
/// 661-item result fixture, and the draft diff that ignores a random seed.
/// Run with: xcodebuild test -scheme comfy-studio-tests
///   -destination 'id=B22445B1-2007-4281-92B0-4B1A6D734F30' CODE_SIGNING_ALLOWED=NO
/// The performance case records XCTClockMetric for one full 661-item sweep of
/// `StageState.evaluate`; read the baseline and average in the xcresult log.
final class StagePerfTests: XCTestCase {

    private func evaluate(
        connection: StudioModel.Connection = .connected,
        isRunning: Bool = false,
        runState: StudioModel.RunState = .idle,
        hasFrame: Bool = false,
        livePreviewsOn: Bool = true,
        hasImage: Bool = false,
        failure: StudioModel.AssetFailure? = nil,
        hasResult: Bool = true
    ) -> StageState {
        StageState.evaluate(
            connection: connection,
            isRunning: isRunning,
            runState: runState,
            hasFrame: hasFrame,
            livePreviewsOn: livePreviewsOn,
            hasImage: hasImage,
            failure: failure,
            runFailureReason: "KSampler: out of memory",
            hasResult: hasResult
        )
    }

    func testStateMapping() {
        // Offline with a take on the stage is offline, never loading (brief 6.1/10.3 B8).
        XCTAssertEqual(evaluate(connection: .offline), .offline)
        XCTAssertEqual(evaluate(connection: .offline, hasImage: true), .ready)
        XCTAssertEqual(evaluate(connection: .connecting), .connecting)
        XCTAssertEqual(evaluate(failure: .missing), .missing)
        XCTAssertEqual(evaluate(failure: .failed("Server error 500")), .failed("Server error 500"))
        XCTAssertEqual(evaluate(), .loading)
        XCTAssertEqual(evaluate(hasImage: true), .ready)
        XCTAssertEqual(evaluate(hasResult: false), .empty)
        XCTAssertEqual(evaluate(isRunning: true, runState: .running, hasFrame: true), .developing)
        XCTAssertEqual(evaluate(isRunning: true, runState: .running), .starting)
        XCTAssertEqual(evaluate(isRunning: true, runState: .queued), .queued)
        XCTAssertEqual(evaluate(isRunning: true, runState: .running, livePreviewsOn: false), .previewsOff)
        XCTAssertEqual(evaluate(runState: .failed), .runFailed("KSampler: out of memory"))
    }

    /// A prompt with Prompt and Avoid text controls behind a sampler, a checkpoint and size.
    private func fixturePrompt(text: String, negative: String, model: String, seed: Int) -> Prompt {
        [
            "1": PromptNode(classType: "CheckpointLoaderSimple", inputs: ["ckpt_name": .string(model)]),
            "3": PromptNode(classType: "CLIPTextEncode", inputs: ["text": .string(text), "clip": .array([.string("1"), .number(1)])]),
            "6": PromptNode(classType: "CLIPTextEncode", inputs: ["text": .string(negative), "clip": .array([.string("1"), .number(1)])]),
            "4": PromptNode(classType: "EmptyLatentImage", inputs: ["width": .number(1024), "height": .number(1024), "batch_size": .number(1)]),
            "5": PromptNode(classType: "KSampler", inputs: [
                "seed": .number(Double(seed)), "steps": .number(20), "cfg": .number(7),
                "positive": .array([.string("3"), .number(0)]),
                "negative": .array([.string("6"), .number(0)]),
            ]),
        ]
    }

    @MainActor
    func testDraftDiff() {
        let running = fixturePrompt(text: "alpine lake", negative: "blurry", model: "a.safetensors", seed: 42)
        let same = running
        XCTAssertEqual(
            StudioModel.computeNextRunChanges(runningPrompt: running, runningWorkflow: "Text to image",
                                              draftPrompt: same, draftWorkflow: "Text to image", seedMode: .fixed),
            [])
        let promptChanged = fixturePrompt(text: "alpine lake at dusk", negative: "blurry", model: "a.safetensors", seed: 42)
        XCTAssertEqual(
            StudioModel.computeNextRunChanges(runningPrompt: running, runningWorkflow: "Text to image",
                                              draftPrompt: promptChanged, draftWorkflow: "Text to image", seedMode: .random),
            ["Prompt"])
        let modelChanged = fixturePrompt(text: "alpine lake", negative: "blurry", model: "b.safetensors", seed: 99)
        // A random seed is not a change; the model is.
        XCTAssertEqual(
            StudioModel.computeNextRunChanges(runningPrompt: running, runningWorkflow: "Text to image",
                                              draftPrompt: modelChanged, draftWorkflow: "Text to image", seedMode: .random),
            ["Model"])
        XCTAssertTrue(
            StudioModel.computeNextRunChanges(runningPrompt: running, runningWorkflow: "Text to image",
                                              draftPrompt: modelChanged, draftWorkflow: "Text to image", seedMode: .fixed)
                .contains("Seed"))
        let avoidChanged = fixturePrompt(text: "alpine lake", negative: "blurry, text", model: "a.safetensors", seed: 42)
        XCTAssertEqual(
            StudioModel.computeNextRunChanges(runningPrompt: running, runningWorkflow: "Text to image",
                                              draftPrompt: avoidChanged, draftWorkflow: "Text to image", seedMode: .random),
            ["Avoid"])
    }

    /// 661-item fixture sweep of the state mapping. The mapping is pure and allocation
    /// light; the metric guards the per-frame cost of asking every stage what it shows.
    func testPerfStageEvaluate661() {
        struct Input {
            let connection: StudioModel.Connection
            let isRunning: Bool
            let runState: StudioModel.RunState
            let hasFrame: Bool
            let livePreviewsOn: Bool
            let hasImage: Bool
            let failure: StudioModel.AssetFailure?
            let hasResult: Bool
        }
        let connections: [StudioModel.Connection] = [.connected, .offline, .connecting]
        let failures: [StudioModel.AssetFailure?] = [nil, .missing, .failed("Timed out")]
        var inputs: [Input] = []
        inputs.reserveCapacity(661)
        for i in 0..<661 {
            inputs.append(Input(
                connection: connections[i % connections.count],
                isRunning: i % 7 == 0,
                runState: i % 7 == 0 ? .running : .idle,
                hasFrame: i % 5 == 0,
                livePreviewsOn: i % 11 != 0,
                hasImage: i % 3 == 0,
                failure: failures[i % failures.count],
                hasResult: i != 660
            ))
        }
        XCTAssertEqual(inputs.count, 661)
        measure(metrics: [XCTClockMetric(), XCTMemoryMetric()]) {
            var checksum = 0
            for _ in 0..<10 {
                for input in inputs {
                    let state = StageState.evaluate(
                        connection: input.connection,
                        isRunning: input.isRunning,
                        runState: input.runState,
                        hasFrame: input.hasFrame,
                        livePreviewsOn: input.livePreviewsOn,
                        hasImage: input.hasImage,
                        failure: input.failure,
                        runFailureReason: "KSampler: out of memory",
                        hasResult: input.hasResult
                    )
                    checksum += state == .ready ? 1 : 0
                }
            }
            XCTAssertGreaterThan(checksum, 0)
        }
    }

    /// Reproducible 661-result model-side workload. Times, per iteration: image
    /// filtering with the prefix(60) limit StageView applies, the newest-image
    /// lookup, and ViewerPaging id-list building plus a mid-list index lookup.
    /// It does not time SwiftUI body evaluation, rendering, or image fetch/decode.
    func testPerfModelSideWorkload661() {
        let results: [ResultItem] = (0..<661).map { i in
            ResultItem(
                id: "take-\(i)", promptId: "run-\(i)", nodeId: "9",
                asset: Asset(filename: "take-\(i).png", subfolder: "", type: "output"),
                title: "Take \(i)", workflow: "Text to image", created: Date(timeIntervalSince1970: Double(i)),
                duration: nil, media: "image", byStudio: true, prompt: [:])
        }
        XCTAssertEqual(results.count, 661)
        measure(metrics: [XCTClockMetric(), XCTMemoryMetric()]) {
            var checksum = 0
            for _ in 0..<10 {
                let images = Array(results.lazy.filter { $0.media == "image" }.prefix(60))
                checksum += images.count
                if let newest = results.first(where: { $0.media == "image" }) {
                    checksum += newest.id.count
                }
                let ids = ViewerPaging.visibleIds(isRunning: true, pageIds: results.map(\.id), liveId: "live")
                checksum += ViewerPaging.index(of: "take-330", in: ids)
            }
            XCTAssertGreaterThan(checksum, 0)
        }
    }

    /// Hosted StageView render/layout over a 661-result model. Unlike the two
    /// model-only measures above, this lays out and draws the real SwiftUI stage
    /// in a window at phone size. The stage shows the hero only (recent takes are
    /// in the History sheet), so the pass cost is the hero over a 661-item history. Tiles need no
    /// server here: with no client their thumbnail loads return at once.
    @MainActor
    func testPerfHostedStageView661Layout() {
        let model = StudioModel()
        model.results = (0..<661).map { i in
            ResultItem(
                id: "take-\(i)", promptId: "run-\(i)", nodeId: "9",
                asset: Asset(filename: "take-\(i).png", subfolder: "", type: "output"),
                title: "Take \(i)", workflow: "Text to image", created: Date(timeIntervalSince1970: Double(i)),
                duration: nil, media: "image", byStudio: true, prompt: [:])
        }
        XCTAssertEqual(model.results.count, 661)
        model.connection = .connected
        let hosting = UIHostingController(rootView: HostedStageFixture(model: model))
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
        window.rootViewController = hosting
        window.makeKeyAndVisible()
        hosting.view.frame = window.bounds
        hosting.view.setNeedsLayout()
        hosting.view.layoutIfNeeded()
        // The stage is pure SwiftUI drawing now that recent takes live in History, so it
        // renders into layers rather than UIKit subviews.
        XCTAssertFalse(hosting.view.subviews.isEmpty && (hosting.view.layer.sublayers ?? []).isEmpty)
        measure(metrics: [XCTClockMetric(), XCTMemoryMetric()]) {
            MainActor.assumeIsolated {
                // Alternate the width so every pass performs a fresh layout.
                let width: CGFloat = hosting.view.bounds.width == 390 ? 394 : 390
                hosting.view.frame = CGRect(x: 0, y: 0, width: width, height: 844)
                hosting.view.setNeedsLayout()
                hosting.view.layoutIfNeeded()
                _ = hosting.view.drawHierarchy(in: hosting.view.bounds, afterScreenUpdates: false)
            }
        }
        window.isHidden = true
    }

    func testBinaryPreviewParsingWithoutBase64() {
        let payload = Data([0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10])
        var event1Jpeg = Data([0, 0, 0, 1, 0, 0, 0, 1])
        event1Jpeg.append(payload)
        let parsed1 = ComfySocket.parseBinary(event1Jpeg)
        XCTAssertEqual(parsed1?.mime, "image/jpeg")
        XCTAssertEqual(parsed1?.imageData, payload)

        let meta = Data(#"{"image_type":"image/webp"}"#.utf8)
        var event4 = Data([0, 0, 0, 4])
        var metaLen = UInt32(meta.count).bigEndian
        withUnsafeBytes(of: &metaLen) { event4.append(contentsOf: $0) }
        event4.append(meta)
        event4.append(payload)
        let parsed4 = ComfySocket.parseBinary(event4)
        XCTAssertEqual(parsed4?.mime, "image/webp")
        XCTAssertEqual(parsed4?.imageData, payload)

        XCTAssertNil(ComfySocket.parseBinary(Data([0, 0, 0, 1, 0, 0, 0, 1])))
        XCTAssertNil(ComfySocket.parseBinary(Data([0, 0, 0, 9, 0, 0, 0, 1, 1])))
    }

    func testResultImageCacheRemovesStage320Thumbnail() {
        let id = "test-evict-320-\(UUID().uuidString)"
        let renderer = UIGraphicsImageRenderer(size: CGSize(width: 4, height: 4))
        let img = renderer.image { _ in }
        ResultImageCache.shared.store(img, for: "\(id)@320")
        XCTAssertNotNil(ResultImageCache.shared.image(for: "\(id)@320"))
        ResultImageCache.shared.remove(prefix: id)
        XCTAssertNil(ResultImageCache.shared.image(for: "\(id)@320"))
    }

    func testResultImageCacheRemovesAllSizesAndAtSignFilenames() {
        let id = "http://srv|run|9|image@2x-\(UUID().uuidString).png"
        let renderer = UIGraphicsImageRenderer(size: CGSize(width: 4, height: 4))
        let img = renderer.image { _ in }
        let sizes = [120, 240, 300, 320, 420, 480, 1600, 2048, 4096]
        for size in sizes {
            ResultImageCache.shared.store(img, for: "\(id)@\(size)")
            XCTAssertNotNil(ResultImageCache.shared.image(for: "\(id)@\(size)"))
        }
        ResultImageCache.shared.store(Data([1, 2, 3]), for: id)
        ResultImageCache.shared.remove(prefix: id)
        XCTAssertNil(ResultImageCache.shared.data(for: id))
        for size in sizes {
            XCTAssertNil(ResultImageCache.shared.image(for: "\(id)@\(size)"), "size \(size) must be evicted")
        }
    }

    func testEditorGraphHandlesDuplicateNodeIdsAndNumericObjectLinks() throws {
        let dupGraph: JSONValue = .object([
            "nodes": .array([
                .object(["id": .number(1), "type": .string("CLIPTextEncode"), "inputs": .array([]), "widgets_values": .array([.string("first")])]),
                .object(["id": .number(1), "type": .string("CLIPTextEncode"), "inputs": .array([]), "widgets_values": .array([.string("second")])]),
            ]),
            "links": .array([]),
        ])
        let parsedDup = try XCTUnwrap(EditorGraphConverter.isEditorGraph(dupGraph))
        let convertedDup = EditorGraphConverter.convert(parsedDup, definitions: [:])
        XCTAssertTrue(convertedDup.issues.contains { $0.contains("duplicate node ids") })

        let objLinkGraph: JSONValue = .object([
            "nodes": .array([
                .object(["id": .number(1), "type": .string("CheckpointLoaderSimple"), "inputs": .array([]), "widgets_values": .array([.string("model.safetensors")])]),
                .object([
                    "id": .number(2),
                    "type": .string("CLIPTextEncode"),
                    "inputs": .array([
                        .object(["name": .string("clip"), "link": .number(7)]),
                    ]),
                    "widgets_values": .array([.string("a cat")]),
                ]),
            ]),
            "links": .array([
                .object([
                    "id": .number(7),
                    "origin_id": .number(1),
                    "origin_slot": .number(1),
                    "target_id": .number(2),
                    "target_slot": .number(0),
                ]),
            ]),
        ])
        let parsedLinks = try XCTUnwrap(EditorGraphConverter.isEditorGraph(objLinkGraph))
        let convertedLinks = EditorGraphConverter.convert(parsedLinks, definitions: [:])
        XCTAssertEqual(convertedLinks.prompt["2"]?.inputs["clip"], .array([.string("1"), .number(1)]))

        // Overflowing numeric node IDs must be rejected cleanly rather than trapping Int(_:).
        let hugeIdGraph: JSONValue = .object([
            "nodes": .array([
                .object(["id": .number(1e30), "type": .string("CLIPTextEncode"), "inputs": .array([])]),
            ]),
            "links": .array([]),
        ])
        XCTAssertNil(EditorGraphConverter.isEditorGraph(hugeIdGraph))
    }

    func testComfySocketRecoversWhenInitialHandshakeFails() {
        let expectation = expectation(description: "reconnecting state emitted on failed handshake")
        let socket = ComfySocket(server: URL(string: "http://127.0.0.1:1")!, clientId: "test-handshake")
        var states: [ComfySocket.ConnectionState] = []
        socket.onState = { state in
            states.append(state)
            if state == .reconnecting && states.count == 1 {
                expectation.fulfill()
            }
        }
        socket.connect()
        wait(for: [expectation], timeout: 5.0)
        socket.stop()
        XCTAssertEqual(states.first, .reconnecting)
    }

    @MainActor
    func testSetValueInPlaceMatchesFullControlsRebuild() throws {
        let model = StudioModel()
        let prompt = fixturePrompt(text: "cat", negative: "blurry", model: "a.safetensors", seed: 7)
        model.workflow = Workflow(
            id: "w", name: "Test", prompt: prompt, pinned: [], bypassed: [], updated: Date(), serverFile: nil
        )
        model.controls = PromptTransform.controlsFor(prompt, definitions: [:])
        let promptControl = try XCTUnwrap(model.controls.first { $0.label == "Prompt" })
        let stepsControl = try XCTUnwrap(model.controls.first { $0.key == "steps" })

        model.setValue(control: promptControl, value: .string("cat in moonlight"))
        XCTAssertEqual(
            model.controls,
            PromptTransform.controlsFor(model.workflow!.prompt, definitions: [:])
        )
        model.setValue(control: stepsControl, value: .number(28))
        XCTAssertEqual(
            model.controls,
            PromptTransform.controlsFor(model.workflow!.prompt, definitions: [:])
        )
    }

    func testTagIndexSearchPrunesLowerPriorityBucketsWithoutChangingOrder() {
        let csv = """
        alpha_one,0,500,alt_alpha
        beta_alpha,0,400,
        gamma,0,300,"alpha_alias,other"
        xxalphaxx,0,200,
        alpha_two,0,100,
        """
        let tags = TagIndex.parse(csv: csv)
        XCTAssertEqual(TagIndex.search(tags, query: "alpha", limit: 2).map(\.tag.name), ["alpha_one", "alpha_two"])
        XCTAssertEqual(
            TagIndex.search(tags, query: "alpha", limit: 4).map(\.tag.name),
            ["alpha_one", "alpha_two", "beta_alpha", "gamma"]
        )
    }
}
