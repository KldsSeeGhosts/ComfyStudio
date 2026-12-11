import XCTest
import SwiftUI
@testable import ComfyStudio

/// The Create redesign's view-side rules: grouping for Advanced, the chooser's thumbnails,
/// the Run as saved gate under Auto, and that the main views lay out at both widths.
final class CreateRedesignTests: XCTestCase {
    private func control(_ nodeId: String, _ key: String, _ label: String, title: String,
                         kind: Control.Kind = .number, value: JSONValue = .number(1)) -> Control {
        Control(id: "\(nodeId):\(key)", nodeId: nodeId, key: key, label: label, nodeTitle: title,
                kind: kind, value: value, choices: nil, group: .sampling, min: nil, max: nil, step: nil)
    }

    func testPassesGroupByNodeInIdOrderAndNameDuplicates() {
        let controls = [
            control("12", "steps", "Steps", title: "Detail pass"),
            control("5", "denoise", "Denoise", title: "KSampler"),
            control("5", "steps", "Steps", title: "KSampler"),
            control("7", "steps", "Steps", title: "KSampler"),
        ]
        let passes = AdvancedSections.passes(controls)
        XCTAssertEqual(passes.map(\.nodeId), ["5", "7", "12"])
        XCTAssertEqual(passes.map(\.title), ["KSampler #5", "KSampler #7", "Detail pass"])
        XCTAssertEqual(passes[0].controlIds, ["5:steps", "5:denoise"], "Steps before Denoise")
    }

    func testEncodersAreSeparateFromTheSelectedModel() {
        let ckpt = control("1", "ckpt_name", "Checkpoint", title: "Load", kind: .select, value: .string("a.safetensors"))
        let vae = control("2", "vae_name", "VAE", title: "VAE", kind: .select, value: .string("v.safetensors"))
        let clip = control("3", "clip_name", "CLIP", title: "CLIP", kind: .select, value: .string("c.safetensors"))
        XCTAssertEqual(ControlGrouping.primaryModelControls([ckpt, vae, clip]).map(\.key), ["ckpt_name"])
        XCTAssertEqual(ControlGrouping.encoderControls([ckpt, vae, clip]).map(\.key), ["vae_name", "clip_name"])
    }

    func testChooserThumbnailIsTheNewestImagePerWorkflow() {
        func item(_ id: String, _ workflow: String, _ media: String = "image") -> ResultItem {
            ResultItem(id: id, promptId: id, nodeId: "9", asset: Asset(filename: id, subfolder: "", type: "output"),
                       title: id, workflow: workflow, created: Date(), duration: nil, media: media,
                       byStudio: true, prompt: [:])
        }
        let newest = WorkflowPicker.newestTakes([
            item("v", "A", "video"), item("a1", "A"), item("a2", "A"), item("b1", "B"),
        ])
        XCTAssertEqual(newest["A"]?.id, "a1")
        XCTAssertEqual(newest["B"]?.id, "b1")
    }

    @MainActor func testRunAsSavedIsBlockedDuringAuto() {
        let model = StudioModel()
        XCTAssertNotNil(RunAsSavedButton.blockedReason(model), "offline blocks it")
        model.auto = true
        XCTAssertEqual(RunAsSavedButton.blockedReason(model),
                       "Turn off Auto first, so a saved run does not add to Auto's runs.")
    }

    /// The wide Edit pane lifts its action bar by the docked keyboard's real overlap: the
    /// full keyboard, the hardware keyboard's suggestion strip alone, and nothing otherwise.
    func testEditPaneKeyboardOverlap() {
        let window: CGFloat = 669
        let paneBottom: CGFloat = 649 // 20 pt home indicator inset below the pane
        func overlap(_ keyboard: CGRect) -> CGFloat {
            EditPane.keyboardOverlap(keyboard: keyboard, windowHeight: window, paneBottom: paneBottom)
        }
        XCTAssertEqual(overlap(.null), 0, "hidden")
        XCTAssertEqual(overlap(CGRect(x: 0, y: 669, width: 951, height: 0)), 0, "zero height")
        XCTAssertEqual(overlap(CGRect(x: 0, y: 669, width: 951, height: 300)), 0, "off screen below")
        XCTAssertEqual(overlap(CGRect(x: 0, y: 389, width: 951, height: 280)), 260, "full keyboard, less the inset")
        XCTAssertEqual(overlap(CGRect(x: 0, y: 607, width: 951, height: 62)), 42, "hardware keyboard strip only")
        XCTAssertEqual(overlap(CGRect(x: 0, y: 659, width: 951, height: 10)), 0, "shorter than the home inset")
        XCTAssertEqual(overlap(CGRect(x: 300, y: 200, width: 320, height: 260)), 0, "floating keyboard")
    }

    @MainActor func testCreateViewsRenderInBothColorSchemesAndWidths() throws {
        let model = StudioModel()
        model.workflowList = ["Portrait", "A very long workflow name that has to truncate in the header"]
        for scheme in [ColorScheme.light, .dark] {
            for width in [390.0, 669.0] {
                let view = VStack {
                    CreateHeader(model: model, showsHistory: nil)
                    Composer(model: model)
                    TuneSections(model: model)
                }
                .frame(width: width, height: 640)
                .environment(\.colorScheme, scheme)
                let renderer = ImageRenderer(content: view)
                renderer.scale = 1
                let image = try XCTUnwrap(renderer.uiImage, "renders at \(width) in \(scheme)")
                XCTAssertEqual(image.size.width, width, accuracy: 1)
            }
        }
    }

    // MARK: Preset choices in Advanced

    func testPresetLabelSplitsIntoChangeAndCurrentValue() {
        let split = PresetChoicesCard.split("Set steps to 24 (now 28)")
        XCTAssertEqual(split.action, "Set steps to 24")
        XCTAssertEqual(split.now, "Now 28")
        XCTAssertEqual(PresetChoicesCard.split("Set steps to 28").now, nil)
        XCTAssertEqual(PresetChoicesCard.spoken("Set second denoise to 0.45 (now 0.4)"),
                       "Set second denoise to 0.45, now 0.4")
        XCTAssertEqual(AdvancedSections.summary([], hasPresets: true), "Presets")
    }

    func testDraftDetailsShowEachLoraWithItsStrength() {
        XCTAssertEqual(DraftDetailsSheet.loraLine("style/manga.safetensors @ 0.55"), "manga, strength 0.55")
        XCTAssertEqual(DraftDetailsSheet.loraLine("plain.safetensors"), "plain")
    }

    @MainActor func testPresetsAreBlockedDuringAutoAndNeverOfferedForAnotherWorkflow() {
        let model = StudioModel()
        XCTAssertNil(PresetChoicesCard.blockedReason(model))
        model.auto = true
        XCTAssertEqual(PresetChoicesCard.blockedReason(model), "Turn off Auto first, so a preset does not change Auto's runs.")
        let state = PresetChoicesState(workflowName: "Other", revision: 0,
                                       list: [.init(id: "x", label: "Set steps to 24", selected: false)])
        XCTAssertTrue(state.choices(for: model).isEmpty, "choices read for another workflow stay hidden")
    }

    #if DEBUG
    /// The offline demo offers choices for its matching workflows and none for the rest,
    /// applies one into the draft only, and Reset to saved puts it back.
    @MainActor func testDemoPresetApplyAndReset() async throws {
        let model = CreateDemo.makeModel()
        // The demo opens its first workflow itself; let that land before switching.
        for _ in 0..<200 where model.workflowName.isEmpty {
            try await Task.sleep(for: .milliseconds(25))
        }
        XCTAssertEqual(model.workflowName, CreateDemo.workflows[0])
        for name in ["Landscape SDXL", "Anime portrait"] {
            await model.loadWorkflow(name: name)
            XCTAssertEqual(model.workflowName, name)
            XCTAssertTrue(model.presetChoices.isEmpty, "\(name) matches no preset")
        }

        await model.loadWorkflow(name: "Anima Aesthetic portrait")
        var state = PresetChoicesState()
        state.refresh(model)
        XCTAssertEqual(state.choices(for: model).map(\.label), ["Set steps to 24 (now 28)", "Set steps to 28"])
        XCTAssertEqual(state.choices(for: model).map(\.selected), [false, true])
        XCTAssertTrue(model.applyPresetChoice(id: "aesthetic-steps-24"))
        XCTAssertEqual(model.control(id: "5:steps")?.value, .number(24))
        XCTAssertEqual(model.editedFieldsVsSaved, ["Settings"])
        state.refresh(model)
        XCTAssertEqual(state.choices(for: model).map(\.selected), [true, false])
        XCTAssertTrue(model.effectiveNextRunSettings?.samplers.first?.contains("24 steps") == true)
        XCTAssertTrue(model.resetDraftToSaved())
        XCTAssertEqual(model.control(id: "5:steps")?.value, .number(28))
        XCTAssertEqual(model.editedFieldsVsSaved, [])

        await model.loadWorkflow(name: "Krea manga sketch")
        XCTAssertEqual(model.presetChoices.map(\.id), ["krea-manga-030", "krea-manga-055"])
        XCTAssertTrue(model.presetChoices[0].selected)
        XCTAssertTrue(model.applyPresetChoice(id: "krea-manga-055"))
        XCTAssertEqual(model.control(id: "10:strength_model")?.value, .number(0.55))
        XCTAssertEqual(model.editedFieldsVsSaved, ["LoRAs"])
        XCTAssertTrue(model.effectiveNextRunSettings?.loras.contains { $0.hasSuffix("@ 0.55") } == true)
        XCTAssertTrue(model.resetDraftToSaved())
        XCTAssertEqual(model.control(id: "10:strength_model")?.value, .number(0.3))
    }
    #endif
}
