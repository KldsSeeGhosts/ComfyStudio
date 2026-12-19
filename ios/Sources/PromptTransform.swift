import Foundation
import CryptoKit

// MARK: - Prompt conversion (mirrors src/workflows.ts)

enum PromptTransform {
    /// A link value: `[nodeId, slot]` pointing at a known node.
    static func isLink(_ value: JSONValue, prompt: Prompt) -> Bool {
        guard let array = value.arrayValue, array.count == 2,
              let id = array[0].stringValue,
              let slot = array[1].numberValue, slot >= 0, slot == slot.rounded(),
              prompt[id] != nil else { return false }
        return true
    }

    /// For every input matching seed|noise_seed: randomize, increment by iteration, or leave.
    static func runPrompt(_ prompt: Prompt, seedMode: SeedMode, iteration: Int) -> Prompt {
        var result = prompt
        for (id, node) in prompt {
            var inputs = node.inputs
            for (key, value) in node.inputs {
                guard value.numberValue != nil, isSeedKey(key) else { continue }
                switch seedMode {
                case .random:
                    var bytes = UInt64()
                    _ = SecRandomCopyBytes(kSecRandomDefault, 8, &bytes)
                    inputs[key] = .unsignedNumber(bytes)
                case .increment:
                    // A seed with no exact UInt64 reading is left alone. Adding to
                    // its Double reading would silently change its low bits.
                    if let seed = value.unsignedValue, let increment = UInt64(exactly: iteration) {
                        let (sum, overflow) = seed.addingReportingOverflow(increment)
                        inputs[key] = .unsignedNumber(overflow ? UInt64.max : sum)
                    }
                case .fixed:
                    break
                }
            }
            result[id] = PromptNode(classType: node.classType, inputs: inputs, title: node.title)
        }
        return result
    }

    enum SeedMode: String, CaseIterable, Sendable {
        case random, fixed, increment
    }

    static func isSeedKey(_ key: String) -> Bool {
        key == "seed" || key == "noise_seed"
    }

    private static let samplingKeyTokens: [String] = [
        "seed", "steps", "cfg", "sampler", "scheduler", "denoise", "strength",
        "ckpt_name", "unet_name", "clip_name", "vae_name", "lora_name", "model_name", "guidance",
    ]

    /// Whether this numeric seed cannot be replayed or incremented exactly. Seeds at or
    /// above 2^53 stored as Double have already lost low bits, and a fractional seed has
    /// no exact reading as the integer ComfyUI sends it as. Large unsigned values stay
    /// exact because they encode as integers.
    static func seedPrecisionRisk(_ value: JSONValue) -> Bool {
        switch value {
        case .largeUnsigned:
            return false
        case .number(let number):
            if number != number.rounded() { return true }
            return abs(number) >= 9_007_199_254_740_992.0
        default:
            return false
        }
    }

    static func hasSeedPrecisionRisk(_ prompt: Prompt) -> Bool {
        prompt.values.contains { node in
            node.inputs.contains { isSeedKey($0.key) && seedPrecisionRisk($0.value) }
        }
    }

    /// The exact graph a normal Generate submits for one run: the draft with this
    /// run's seed handling, bypassed nodes rewired out, and the output mode applied.
    /// A bypass that cannot rewire throws instead of submitting the unbypassed graph.
    static func prepareDraftRun(
        _ prompt: Prompt, bypassed: [String], seedMode: SeedMode, iteration: Int,
        outputMode: OutputMode, workflowName: String, definitions: NodeDefinitions
    ) throws -> Prompt {
        let seeded = runPrompt(prompt, seedMode: seedMode, iteration: iteration)
        let unbypassed = try bypassNodes(seeded, ids: bypassed, definitions: definitions)
        return applyOutputMode(unbypassed, mode: outputMode, workflowName: workflowName)
    }

    /// Drops bypassed nodes and rewires consumers to the bypassed node's matching input,
    /// the way ComfyUI's bypass works.
    static func bypassNodes(_ prompt: Prompt, ids: [String], definitions: NodeDefinitions) throws -> Prompt {
        let skip = Set(ids.filter { prompt[$0] != nil })
        guard !skip.isEmpty else { return prompt }
        var resolved: [String: JSONValue] = [:]
        var result: [String: PromptNode] = [:]
        for (id, node) in prompt where !skip.contains(id) {
            var inputs: [String: JSONValue] = [:]
            for (key, value) in node.inputs {
                if isLink(value, prompt: prompt), let resolvedValue = try passThrough(value, prompt: prompt, skip: skip, definitions: definitions, resolved: &resolved) {
                    inputs[key] = resolvedValue
                } else {
                    inputs[key] = value
                }
            }
            result[id] = PromptNode(classType: node.classType, inputs: inputs, title: node.title)
        }
        return result
    }

    private static func passThrough(_ initial: JSONValue, prompt: Prompt, skip: Set<String>, definitions: NodeDefinitions, resolved: inout [String: JSONValue]) throws -> JSONValue? {
        var link = initial
        var seen = Set<String>()
        while true {
            guard let array = link.arrayValue, array.count == 2,
                  let id = array[0].stringValue, prompt[id] != nil, skip.contains(id) else { return link }
            let cacheKey = "\(id)|\(array[1])"
            if let cached = resolved[cacheKey] { return cached }
            if seen.contains(id) {
                throw ComfyError.workflow("Cannot bypass node #\(id): its connections contain a cycle. Turn the node back on.")
            }
            seen.insert(id)
            guard let node = prompt[id] else { return nil }
            let definition = definitions[node.classType]
            let slot = Int(array[1].numberValue ?? 0)
            let links = node.inputs.filter { isLink($0.value, prompt: prompt) }
            let declared = Self.declaredInputs(definition)
            let outputType = definition?.output?[safe: slot]
            let matches = outputType.map { type in
                links.filter { entry in
                    declared[entry.key]?["type"]?.stringValue == type
                }
            } ?? []
            let match: (key: String, value: JSONValue)?
            if definition?.output != nil {
                match = matches.count == 1 ? matches.first : nil
            } else {
                match = links.sorted(by: { $0.key < $1.key })[safe: slot]
            }
            guard let match else {
                throw ComfyError.workflow("Cannot bypass \(node.classType) #\(id): output \(slot) has no unambiguous matching input. Turn the node back on.")
            }
            link = match.value
        }
    }

    private static let temporaryNodes: Set<String> = {
        guard let url = Bundle.main.url(forResource: "temporary-nodes", withExtension: "txt"),
              let names = try? String(contentsOf: url, encoding: .utf8) else { return [] }
        return Set(names.split(whereSeparator: \.isNewline).map(String.init))
    }()

    static func temporaryPrompt(_ prompt: Prompt, definitions: NodeDefinitions) throws -> Prompt {
        let result = applyOutputMode(prompt, mode: .preview, workflowName: "")
        guard result.values.contains(where: { $0.classType == "PreviewImage" }) else {
            throw ComfyError.workflow("This workflow has no temporary image output.")
        }
        for node in result.values where node.classType != "PreviewImage" {
            guard temporaryNodes.contains(node.classType), definitions[node.classType]?.outputNode != true else {
                throw ComfyError.workflow("Temporary images only. Unsupported node: \(node.classType).")
            }
            if node.classType.hasPrefix("LoadImage") {
                guard let path = node.inputs["image"]?.stringValue?.lowercased(),
                      !path.isEmpty, !path.contains("mado"), !path.contains("suki") else {
                    throw ComfyError.workflow("Choose a separate source image for this workflow.")
                }
            }
        }
        return result
    }

    /// Rewrites output nodes for the run only: save rewrites PreviewImage into SaveImage,
    /// preview rewrites SaveImage into PreviewImage. The stored workflow never changes.
    static func applyOutputMode(_ prompt: Prompt, mode: OutputMode, workflowName: String) -> Prompt {
        guard mode != .workflow else { return prompt }
        let from = mode == .save ? "PreviewImage" : "SaveImage"
        guard prompt.values.contains(where: { $0.classType == from }) else { return prompt }
        var result = prompt
        let prefix = "ComfyStudio/" + (ComfyClient.safeName(workflowName).isEmpty ? "Studio" : ComfyClient.safeName(workflowName))
        for (id, node) in prompt where node.classType == from {
            if mode == .save {
                var inputs = node.inputs.filter { $0.key != "filename_prefix" }
                inputs["filename_prefix"] = .string(prefix)
                result[id] = PromptNode(classType: "SaveImage", inputs: inputs, title: node.title)
            } else {
                let inputs = node.inputs.filter { $0.key != "filename_prefix" }
                result[id] = PromptNode(classType: "PreviewImage", inputs: inputs, title: node.title)
            }
        }
        return result
    }

    /// Whether a run keeps its images (any Save node) or only previews them.
    static func outputKind(_ prompt: Prompt) -> String {
        let classes = prompt.values.map(\.classType)
        let saves = classes.contains { $0.hasPrefix("Save") }
        let previews = classes.contains("PreviewImage")
        return saves && previews ? "mixed" : saves ? "saved" : previews ? "temporary" : "unknown"
    }

    // MARK: Controls

    /// Declared inputs merged required+optional, keyed `name → ["type", options]`-style JSON.
    static func declaredInputs(_ definition: NodeDefinition?) -> [String: [String: JSONValue]] {
        guard let definition else { return [:] }
        var result: [String: [String: JSONValue]] = [:]
        for source in [definition.input?.required ?? [:], definition.input?.optional ?? [:]] {
            for (key, spec) in source {
                var entry: [String: JSONValue] = [:]
                if spec.count > 0 { entry["type"] = spec[0] }
                if spec.count > 1, let options = spec[1].objectValue {
                    for (optionKey, optionValue) in options { entry[optionKey] = optionValue }
                }
                result[key] = entry
            }
        }
        return result
    }

    /// Non-link inputs become controls, classified exactly like `controlsFor` in src/workflows.ts.
    static func controlsFor(_ prompt: Prompt, definitions: NodeDefinitions) -> [Control] {
        let positives = textSources(prompt, input: "positive")
        let negatives = textSources(prompt, input: "negative")
        var controls: [Control] = []
        for (id, node) in prompt {
            let definition = definitions[node.classType]
            let declared = declaredInputs(definition)
            for (key, value) in node.inputs {
                if isLink(value, prompt: prompt) { continue }
                let declaredEntry = declared[key]
                let choices: [JSONValue]?
                if let typeEntry = declaredEntry?["type"], case .array(let typeArray) = typeEntry, !typeArray.isEmpty {
                    choices = typeArray
                } else {
                    choices = nil
                }
                var group = Control.Group.other
                var label = Self.humanize(key)
                var kind: Control.Kind
                switch value {
                case .number, .largeUnsigned: kind = .number
                case .bool: kind = .boolean
                case .string: kind = .text
                default: kind = .json
                }
                if choices != nil { kind = .select }
                if key == "image", node.classType.lowercased().contains("loadimage") {
                    group = .referenceImages
                    kind = .image
                } else if ["text", "prompt", "positive", "negative"].contains(key), case .string = value {
                    group = .prompt
                    if negatives.contains(id) { label = "Negative prompt" }
                    else if positives.contains(id) { label = "Prompt" }
                    else { label = node.title ?? Self.humanize(key) }
                } else if ["width", "height", "batch_size", "length", "frames", "frame_rate"].contains(key) {
                    group = .image
                } else if Self.samplingKeyTokens.contains(where: { key.contains($0) }) {
                    group = .sampling
                }
                controls.append(Control(
                    id: "\(id):\(key)", nodeId: id, key: key, label: label,
                    nodeTitle: node.title ?? definition?.displayName ?? node.classType,
                    kind: kind, value: value, choices: choices, group: group,
                    min: declaredEntry?["min"]?.numberValue,
                    max: declaredEntry?["max"]?.numberValue,
                    step: declaredEntry?["step"]?.numberValue
                ))
            }
        }
        return controls.sorted { a, b in
            let aNegative = a.label == "Negative prompt"
            let bNegative = b.label == "Negative prompt"
            if aNegative != bNegative { return !aNegative }
            return a.id < b.id
        }
    }

    static let fieldLabels: [String: String] = [
        "ckpt_name": "Model", "unet_name": "Model", "sampler_name": "Sampler", "scheduler": "Scheduler",
        "cfg": "CFG scale", "denoise": "Denoise", "lora_name": "LoRA", "clip_name": "Text encoder",
        "vae_name": "VAE", "noise_seed": "Seed", "batch_size": "Batch size", "strength_model": "LoRA strength",
    ]

    static func humanize(_ value: String) -> String {
        if let known = fieldLabels[value] { return known }
        var text = value.replacingOccurrences(of: "_", with: " ")
        for acronym in ["cfg", "vae", "clip", "lora"] {
            text = text.replacingOccurrences(of: acronym, with: acronym.uppercased(), options: .caseInsensitive)
        }
        guard let first = text.first else { return text }
        return first.uppercased() + text.dropFirst()
    }

    /// Node ids upstream of a sampler's `positive`/`negative` input whose text is a literal string.
    static func textSources(_ prompt: Prompt, input: String) -> Set<String> {
        var pending: [String] = []
        for node in prompt.values {
            if node.classType.lowercased().contains("sampler"),
               case .array(let link)? = node.inputs[input],
               let sourceId = link.first?.stringValue {
                pending.append(sourceId)
            }
        }
        var seen = Set<String>()
        var results = Set<String>()
        while let id = pending.popLast() {
            guard !seen.contains(id), let node = prompt[id] else { continue }
            seen.insert(id)
            if case .string = node.inputs["text"] { results.insert(id); continue }
            if case .string = node.inputs["prompt"] { results.insert(id); continue }
            for value in node.inputs.values {
                if case .array(let link) = value, let sourceId = link.first?.stringValue {
                    pending.append(sourceId)
                }
            }
        }
        return results
    }

    /// The main positive prompt text, matching `promptText` in src/workflows.ts.
    static func promptText(_ prompt: Prompt) -> String {
        let controls = controlsFor(prompt, definitions: [:])
        if let promptControl = controls.first(where: { $0.label == "Prompt" }), case .string(let text) = promptControl.value {
            return text
        }
        if let any = controls.first(where: { $0.group == .prompt && $0.label != "Negative prompt" }), case .string(let text) = any.value {
            return text
        }
        return ""
    }

    /// Every output file of a history entry becomes a result, ordered newest first.
    static func resultsFromHistory(_ history: [String: HistoryEntry], server: String) -> [ResultItem] {
        var results: [ResultItem] = []
        for (promptId, entry) in history {
            guard let queueItem = entry.prompt else { continue }
            let prompt = queueItem.prompt
            let extra = queueItem.extra
            let messages = (entry.status?.messages ?? []).compactMap(\.arrayValue)
            let start = messages.first(where: { $0.first?.stringValue == "execution_start" })?.last?.objectValue?["timestamp"]?.numberValue
            let end = messages.last(where: { ["execution_success", "execution_error"].contains($0.first?.stringValue ?? "") })?.last?.objectValue?["timestamp"]?.numberValue
            var title: String?
            for (nodeId, output) in entry.outputs ?? [:] {
                for values in output.objectValue?.values ?? [:].values {
                    for value in values.arrayValue ?? [] {
                        guard let object = value.objectValue, let filename = object["filename"]?.stringValue else { continue }
                        let asset = Asset(
                            filename: filename,
                            subfolder: object["subfolder"]?.stringValue ?? "",
                            type: object["type"]?.stringValue ?? "output"
                        )
                        if title == nil { title = Self.promptText(prompt) }
                        let extension_ = (filename.split(separator: ".").last.map(String.init) ?? "").lowercased()
                        let workflow = extra["studio_workflow"]?.stringValue
                        let created = extra["create_time"]?.numberValue ?? start ?? 0
                        results.append(ResultItem(
                            id: "\(server)|\(promptId)|\(nodeId)|\(asset.subfolder)/\(asset.filename)",
                            promptId: promptId, nodeId: nodeId, asset: asset,
                            title: title?.isEmpty == false ? title! : asset.filename,
                            workflow: workflow ?? "Server history",
                            created: Date(timeIntervalSince1970: created / 1000),
                            duration: start != nil && end != nil ? (end! - start!) / 1000 : nil,
                            media: ["mp4", "webm", "mov", "mkv"].contains(extension_) ? "video"
                                : ["wav", "mp3", "flac", "ogg"].contains(extension_) ? "audio" : "image",
                            byStudio: workflow != nil,
                            prompt: prompt,
                            queueNumber: queueItem.number
                        ))
                    }
                }
            }
        }
        return results.sorted(by: ResultItem.newestFirst)
    }

    /// Recommended sampler values for a distilled model file. Mirrors
    /// `SamplingProfile` in `crates/comfy-core/src/sampling.rs`.
    struct SamplingProfile: Equatable {
        var steps: Double
        var cfg: Double
        var samplerName: String
        var scheduler: String

        var values: [(String, JSONValue)] {
            [
                ("steps", .number(steps)),
                ("cfg", .number(cfg)),
                ("sampler_name", .string(samplerName)),
                ("scheduler", .string(scheduler)),
            ]
        }
    }

    /// Anima Turbo runs in 10 steps at CFG 1, where the full Anima model
    /// takes about 30 steps at CFG 4.
    static let animaTurboProfile = SamplingProfile(steps: 10, cfg: 1, samplerName: "euler", scheduler: "simple")

    /// Krea 2 Turbo runs in 8 steps at CFG 1, the values in ComfyUI's own
    /// Krea 2 Turbo template subgraph.
    static let krea2TurboProfile = SamplingProfile(steps: 8, cfg: 1, samplerName: "euler", scheduler: "simple")

    /// The recommended sampling for a model file name, when the file is a
    /// distilled model with a known profile. The match is case-insensitive
    /// and uses the file name only, so `One obsession_animaV5turbo.safetensors`
    /// and `Anima-Turbo-v1.1.safetensors` both count as Anima Turbo. The
    /// exclusions mirror the Anima rule in `model_family`: Animagine and
    /// other "xl" names are SDXL, and AnimateDiff is a motion module.
    /// Krea 2 names mirror the `krea2` rule in `model_family`, so Flux Krea
    /// dev, which says krea with no 2, gets no profile.
    static func samplingProfile(forModelFile name: String) -> SamplingProfile? {
        let fileName = name
            .split(whereSeparator: { $0 == "/" || $0 == "\\" })
            .last
            .map(String.init) ?? name
        let lower = fileName.lowercased()
        let isKrea2 = lower.contains("krea2") || lower.contains("krea_2")
            || lower.contains("krea-2") || lower.contains("krea 2")
        if isKrea2, lower.contains("turbo") {
            return krea2TurboProfile
        }
        guard lower.contains("anima"), lower.contains("turbo"),
              !lower.contains("animagine"), !lower.contains("animate"),
              !lower.contains("animation"), !lower.contains("xl") else { return nil }
        return animaTurboProfile
    }

    /// The sampler nodes fed by the model loader at `modelNode`: every
    /// sampler downstream of it, through any nodes in between. When no
    /// sampler is downstream, every sampler in the graph is returned.
    static func samplerNodes(forModelNode modelNode: String, in prompt: Prompt) -> [String] {
        func isSampler(_ id: String) -> Bool {
            prompt[id]?.classType.lowercased().contains("sampler") ?? false
        }
        var seen: Set<String> = [modelNode]
        var queue = [modelNode]
        var samplers: [String] = []
        while !queue.isEmpty {
            let current = queue.removeFirst()
            for (id, node) in prompt where !seen.contains(id) {
                let fedByCurrent = node.inputs.values.contains { value in
                    guard case .array(let link) = value, let source = link.first?.stringValue else { return false }
                    return source == current && isLink(value, prompt: prompt)
                }
                if fedByCurrent {
                    seen.insert(id)
                    if isSampler(id) { samplers.append(id) }
                    queue.append(id)
                }
            }
        }
        if samplers.isEmpty {
            samplers = prompt.keys.filter(isSampler)
        }
        return samplers.sorted()
    }

    static func withInput(_ prompt: Prompt, nodeId: String, key: String, value: JSONValue) -> Prompt {
        var result = prompt
        guard var node = result[nodeId] else { return result }
        node.inputs[key] = value
        result[nodeId] = node
        return result
    }

    /// The prompt with numeric seed values masked, so an untouched draft compares
    /// equal to its saved copy after the seed controls moved.
    static func maskedSeeds(_ prompt: Prompt) -> Prompt {
        var result = prompt
        for (id, node) in prompt {
            var inputs = node.inputs
            for key in ["seed", "noise_seed"] where inputs[key] != nil {
                switch inputs[key] {
                case .number, .largeUnsigned: inputs[key] = .number(0)
                default: break
                }
            }
            result[id] = PromptNode(classType: node.classType, inputs: inputs, title: node.title)
        }
        return result
    }

    // MARK: Preset choices (mirrors crates/comfy-core/src/presets.rs)

    /// One tappable preset choice: a stable id for apply-by-id, a label naming
    /// the actual change from the values the draft carries now, and whether
    /// the draft already runs that way.
    struct PresetChoice: Equatable, Sendable {
        var id: String
        var label: String
        var selected: Bool
    }

    private enum PresetLead {
        case turbo(first: String, second: String)
        case aesthetic(sampler: String)
        case janima(second: String)
        case krea(manga: String)
    }

    private static let presetTurboFile = "one obsession_animav5turbo.safetensors"
    private static let presetAestheticFile = "anima_aestheticv11.safetensors"
    private static let presetJanimaFile = "anima_final_v2_bf16.safetensors"
    private static let presetJanimaLora = "bunnyslop_ani_v777.safetensors"
    private static let presetKreaFile = "sick_ollie_krea2_mxfp8.safetensors"
    private static let presetKreaSda = "krea2_turbo_sda_v1.0_comfy.safetensors"
    private static let presetKreaManga = "anime-sketch-style-krea-krea-2-base-epoch-11.safetensors"

    private static func presetBasename(_ name: String) -> String {
        (name.split(whereSeparator: { $0 == "/" || $0 == "\\" }).last.map(String.init) ?? name).lowercased()
    }

    private static func presetClass(_ prompt: Prompt, _ id: String) -> String {
        prompt[id]?.classType.lowercased() ?? ""
    }

    private static func presetNum(_ prompt: Prompt, _ id: String, _ key: String) -> Double? {
        prompt[id]?.inputs[key]?.numberValue
    }

    private static func presetIntIs(_ prompt: Prompt, _ id: String, _ key: String, _ expected: Double) -> Bool {
        guard let value = presetNum(prompt, id, key) else { return false }
        return value == expected && value.truncatingRemainder(dividingBy: 1) == 0
    }

    private static func presetStrIs(_ prompt: Prompt, _ id: String, _ key: String, _ expected: String) -> Bool {
        prompt[id]?.inputs[key]?.stringValue == expected
    }

    private static func presetLink(_ prompt: Prompt, _ id: String, _ key: String) -> String? {
        guard let value = prompt[id]?.inputs[key], isLink(value, prompt: prompt),
              let array = value.arrayValue, let source = array.first?.stringValue else { return nil }
        return source
    }

    private static func presetOutputAncestry(_ prompt: Prompt) -> Set<String> {
        var seen = Set<String>()
        var queue: [String] = []
        for (id, node) in prompt {
            let lc = node.classType.lowercased()
            if lc.contains("saveimage") || lc.contains("previewimage") {
                seen.insert(id)
                queue.append(id)
            }
        }
        while !queue.isEmpty {
            let current = queue.removeFirst()
            guard let node = prompt[current] else { continue }
            for value in node.inputs.values where isLink(value, prompt: prompt) {
                guard let array = value.arrayValue, let src = array.first?.stringValue else { continue }
                if seen.insert(src).inserted { queue.append(src) }
            }
        }
        return seen
    }

    private static func presetModelAncestry(_ prompt: Prompt, from: String) -> Set<String> {
        var seen = Set<String>()
        var current = presetLink(prompt, from, "model")
        while let id = current {
            if !seen.insert(id).inserted { break }
            current = presetLink(prompt, id, "model")
        }
        return seen
    }

    private static func presetActiveSamplers(_ prompt: Prompt, _ ancestry: Set<String>, exactClass: String) -> [String] {
        ancestry.filter { presetClass(prompt, $0) == exactClass }.sorted()
    }

    private static func presetSamplerIs(_ prompt: Prompt, _ id: String, steps: Double, cfg: Double, scheduler: String, denoise: Double) -> Bool {
        presetIntIs(prompt, id, "steps", steps)
            && presetNum(prompt, id, "cfg") == cfg
            && presetStrIs(prompt, id, "scheduler", scheduler)
            && presetNum(prompt, id, "denoise") == denoise
            && prompt[id]?.inputs["sampler_name"]?.stringValue != nil
    }

    private static func presetFmtNum(_ value: Double) -> String {
        if value == value.rounded(), let int = Int64(exactly: value) { return String(int) }
        return String(value)
    }

    /// Whether every node on the model chain upstream of `from` is live.
    private static func presetModelChainLive(_ prompt: Prompt, from: String, off: Set<String>) -> Bool {
        presetModelAncestry(prompt, from: from).allSatisfy { !off.contains($0) }
    }

    /// Whether some output reaches `target` along a path with no bypassed node.
    private static func presetHasLiveOutputPath(_ prompt: Prompt, target: String, off: Set<String>) -> Bool {
        func dfs(_ node: String, seen: Set<String>) -> Bool {
            if node == target { return true }
            if off.contains(node) || seen.contains(node) { return false }
            guard let current = prompt[node] else { return false }
            var nextSeen = seen
            nextSeen.insert(node)
            return current.inputs.values.contains { value in
                isLink(value, prompt: prompt)
                    && value.arrayValue?.first?.stringValue.map({ dfs($0, seen: nextSeen) }) == true
            }
        }
        return prompt.keys.contains { id in
            let lc = presetClass(prompt, id)
            return (lc.contains("saveimage") || lc.contains("previewimage")) && dfs(id, seen: [])
        }
    }

    private static func presetHiresPair(_ prompt: Prompt, scale: Double) -> (first: String, up: String, second: String)? {
        let ancestry = presetOutputAncestry(prompt)
        let samplers = presetActiveSamplers(prompt, ancestry, exactClass: "ksampler")
        guard samplers.count == 2 else { return nil }
        var found: [(String, String, String)] = []
        for second in samplers {
            guard let up = presetLink(prompt, second, "latent_image"),
                  presetClass(prompt, up) == "latentupscaleby",
                  presetNum(prompt, up, "scale_by") == scale,
                  presetStrIs(prompt, up, "upscale_method", "bislerp"),
                  let first = presetLink(prompt, up, "samples"),
                  samplers.contains(first), first != second else { continue }
            found.append((first, up, second))
        }
        return found.count == 1 ? found[0] : nil
    }

    private static func presetLorasNamed(_ prompt: Prompt, file: String) -> [String] {
        prompt.filter { _, node in
            node.classType.lowercased().contains("lora")
                && node.inputs["lora_name"]?.stringValue.map({ presetBasename($0) == file }) == true
        }.map(\.key).sorted()
    }

    private static func presetKreaUpscalePath(_ prompt: Prompt, second: String, bypassed: Set<String>) -> Bool {
        func dfs(_ node: String, phase: Int, seen: Set<String>) -> Bool {
            if node == second { return phase == 2 }
            if bypassed.contains(node) || seen.contains(node) { return false }
            let lc = presetClass(prompt, node)
            let nextPhase: Int
            switch phase {
            case 0 where lc.contains("resize") || lc.contains("imagescale"): nextPhase = 0
            case 0 where lc.contains("imageupscale"): nextPhase = 1
            case 1 where lc.contains("resize") || lc.contains("imagescale"): nextPhase = 1
            case 1 where lc.contains("vaedecode"): nextPhase = 2
            case 2 where lc.contains("vaedecode"): nextPhase = 2
            default:
                if lc.contains("saveimage") || lc.contains("previewimage") { nextPhase = phase } else { return false }
            }
            guard let current = prompt[node] else { return false }
            var nextSeen = seen
            nextSeen.insert(node)
            return current.inputs.values.contains { value in
                isLink(value, prompt: prompt)
                    && value.arrayValue?.first?.stringValue.map({ dfs($0, phase: nextPhase, seen: nextSeen) }) == true
            }
        }
        return prompt.keys.contains { id in
            let lc = presetClass(prompt, id)
            return (lc.contains("saveimage") || lc.contains("previewimage")) && dfs(id, phase: 0, seen: [])
        }
    }

    private static func presetDetect(_ prompt: Prompt, bypassed: [String]) -> PresetLead? {
        let off = Set(bypassed)
        let ancestry = presetOutputAncestry(prompt)
        var matched: [(file: String, loader: String)] = []
        for (id, node) in prompt where node.classType.lowercased().contains("loader") {
            for key in ["ckpt_name", "unet_name"] {
                guard let name = node.inputs[key]?.stringValue else { continue }
                let base = presetBasename(name)
                if [presetTurboFile, presetAestheticFile, presetJanimaFile, presetKreaFile].contains(base) {
                    matched.append((base, id))
                }
            }
        }
        guard matched.count == 1 else { return nil }
        let (file, loader) = matched[0]
        guard ancestry.contains(loader), !off.contains(loader) else { return nil }
        func live(_ id: String) -> Bool { ancestry.contains(id) && !off.contains(id) }

        if file == presetTurboFile {
            guard let (first, up, second) = presetHiresPair(prompt, scale: 1.5),
                  live(first), live(second), live(up),
                  presetSamplerIs(prompt, first, steps: 10, cfg: 1, scheduler: "simple", denoise: 1),
                  presetSamplerIs(prompt, second, steps: 5, cfg: 1, scheduler: "simple", denoise: 0.4),
                  presetModelAncestry(prompt, from: first).contains(loader),
                  presetModelAncestry(prompt, from: second).contains(loader),
                  presetModelChainLive(prompt, from: first, off: off),
                  presetModelChainLive(prompt, from: second, off: off),
                  presetHasLiveOutputPath(prompt, target: second, off: off) else { return nil }
            return .turbo(first: first, second: second)
        }

        if file == presetAestheticFile {
            let samplers = presetActiveSamplers(prompt, ancestry, exactClass: "ksampler")
            guard samplers.count == 1, let sampler = samplers.first,
                  let overrideNode = presetLink(prompt, sampler, "model"),
                  live(sampler), live(overrideNode),
                  presetClass(prompt, overrideNode) == "cfgoverride",
                  presetNum(prompt, overrideNode, "cfg") == 1,
                  presetNum(prompt, overrideNode, "start_percent") == 0.7,
                  presetNum(prompt, overrideNode, "end_percent") == 1,
                  presetModelAncestry(prompt, from: sampler).contains(overrideNode),
                  presetModelAncestry(prompt, from: overrideNode).contains(loader),
                  presetModelChainLive(prompt, from: sampler, off: off),
                  presetHasLiveOutputPath(prompt, target: sampler, off: off),
                  presetStrIs(prompt, sampler, "sampler_name", "res_multistep"),
                  presetNum(prompt, sampler, "cfg") == 4,
                  presetStrIs(prompt, sampler, "scheduler", "simple"),
                  presetNum(prompt, sampler, "denoise") == 1,
                  let steps = presetNum(prompt, sampler, "steps"),
                  steps.truncatingRemainder(dividingBy: 1) == 0 else { return nil }
            return .aesthetic(sampler: sampler)
        }

        if file == presetJanimaFile {
            let loras = presetLorasNamed(prompt, file: presetJanimaLora)
            guard loras.count == 1, let lora = loras.first,
                  live(lora), presetNum(prompt, lora, "strength_model") == 0.8,
                  presetModelAncestry(prompt, from: lora).contains(loader),
                  let (first, up, second) = presetHiresPair(prompt, scale: 1.54),
                  live(first), live(second), live(up),
                  presetSamplerIs(prompt, first, steps: 18, cfg: 4, scheduler: "simple", denoise: 1),
                  presetStrIs(prompt, first, "sampler_name", "res_multistep"),
                  presetIntIs(prompt, second, "steps", 9),
                  presetNum(prompt, second, "cfg") == 4,
                  presetStrIs(prompt, second, "sampler_name", "res_multistep"),
                  presetStrIs(prompt, second, "scheduler", "simple"),
                  presetNum(prompt, second, "denoise") != nil,
                  presetModelChainLive(prompt, from: first, off: off),
                  presetModelChainLive(prompt, from: second, off: off),
                  presetHasLiveOutputPath(prompt, target: second, off: off),
                  let firstOverride = presetLink(prompt, first, "model"),
                  let secondOverride = presetLink(prompt, second, "model"),
                  firstOverride != secondOverride,
                  live(firstOverride), live(secondOverride),
                  presetClass(prompt, firstOverride) == "cfgoverride",
                  presetClass(prompt, secondOverride) == "cfgoverride",
                  presetNum(prompt, firstOverride, "cfg") == 1,
                  presetNum(prompt, firstOverride, "start_percent") == 0.55,
                  presetNum(prompt, firstOverride, "end_percent") == 1,
                  presetNum(prompt, secondOverride, "cfg") == 1,
                  presetNum(prompt, secondOverride, "start_percent") == 0.72,
                  presetNum(prompt, secondOverride, "end_percent") == 1,
                  presetModelAncestry(prompt, from: firstOverride).contains(lora),
                  presetModelAncestry(prompt, from: secondOverride).contains(lora) else { return nil }
            return .janima(second: second)
        }

        let mangas = presetLorasNamed(prompt, file: presetKreaManga)
        let sdas = presetLorasNamed(prompt, file: presetKreaSda)
        guard mangas.count == 1, sdas.count == 1, let manga = mangas.first, let sda = sdas.first,
              live(manga), live(sda),
              presetNum(prompt, manga, "strength_model") != nil,
              presetNum(prompt, sda, "strength_model") == 1,
              presetModelAncestry(prompt, from: manga).contains(loader),
              presetModelAncestry(prompt, from: sda).contains(manga),
              presetModelChainLive(prompt, from: manga, off: off),
              presetModelChainLive(prompt, from: sda, off: off) else { return nil }
        let samplers = presetActiveSamplers(prompt, ancestry, exactClass: "ksampleradvanced")
        guard samplers.count == 2 else { return nil }
        let chained = samplers.compactMap { second -> (String, String)? in
            guard let first = presetLink(prompt, second, "latent_image"), samplers.contains(first) else { return nil }
            return (first, second)
        }
        guard chained.count == 1 else { return nil }
        let (first, second) = chained[0]
        func pass(_ id: String, start: Double, end: Double, noise: String, leftover: String) -> Bool {
            presetIntIs(prompt, id, "steps", 8)
                && presetNum(prompt, id, "cfg") == 1
                && presetStrIs(prompt, id, "sampler_name", "euler")
                && presetStrIs(prompt, id, "scheduler", "beta")
                && presetIntIs(prompt, id, "start_at_step", start)
                && presetIntIs(prompt, id, "end_at_step", end)
                && presetStrIs(prompt, id, "add_noise", noise)
                && presetStrIs(prompt, id, "return_with_leftover_noise", leftover)
                && presetNum(prompt, id, "noise_seed") != nil
        }
        guard live(first), live(second),
              pass(first, start: 0, end: 2, noise: "enable", leftover: "enable"),
              pass(second, start: 2, end: 10000, noise: "disable", leftover: "disable"),
              presetModelAncestry(prompt, from: first).contains(sda),
              presetModelAncestry(prompt, from: second).contains(manga),
              !presetModelAncestry(prompt, from: second).contains(sda),
              presetModelChainLive(prompt, from: first, off: off),
              presetModelChainLive(prompt, from: second, off: off),
              presetKreaUpscalePath(prompt, second: second, bypassed: off) else { return nil }
        return .krea(manga: manga)
    }

    /// The choices the draft offers right now, or none when its graph matches
    /// no lead. Reading them changes nothing.
    static func presetChoices(prompt: Prompt, bypassed: [String]) -> [PresetChoice] {
        switch presetDetect(prompt, bypassed: bypassed) {
        case .turbo(let first, let second):
            let curFirst = prompt[first]?.inputs["sampler_name"]?.stringValue ?? ""
            let curSecond = prompt[second]?.inputs["sampler_name"]?.stringValue ?? ""
            return ["er_sde", "euler_ancestral"].map { target in
                let selected = curFirst == target && curSecond == target
                let label: String
                if selected {
                    label = "Set both samplers to \(target)"
                } else if curFirst == curSecond {
                    label = "Set both samplers to \(target) (now \(curFirst))"
                } else {
                    label = "Set both samplers to \(target) (now \(curFirst) and \(curSecond))"
                }
                return PresetChoice(id: "turbo-\(target)", label: label, selected: selected)
            }
        case .aesthetic(let sampler):
            let current = presetNum(prompt, sampler, "steps") ?? 0
            return [24.0, 28.0].map { target in
                let selected = current == target
                let shown = presetFmtNum(target)
                return PresetChoice(
                    id: "aesthetic-steps-\(shown)",
                    label: selected ? "Set steps to \(shown)" : "Set steps to \(shown) (now \(presetFmtNum(current)))",
                    selected: selected)
            }
        case .janima(let second):
            let current = presetNum(prompt, second, "denoise") ?? 0
            return [(0.35, "035", "0.35"), (0.45, "045", "0.45")].map { target, suffix, shown in
                let selected = current == target
                return PresetChoice(
                    id: "janima-denoise-\(suffix)",
                    label: selected ? "Set second denoise to \(shown)" : "Set second denoise to \(shown) (now \(presetFmtNum(current)))",
                    selected: selected)
            }
        case .krea(let manga):
            let current = presetNum(prompt, manga, "strength_model") ?? 0
            return [(0.3, "030", "0.30"), (0.55, "055", "0.55")].map { target, suffix, shown in
                let selected = current == target
                return PresetChoice(
                    id: "krea-manga-\(suffix)",
                    label: selected ? "Set Manga LoRA strength to \(shown)" : "Set Manga LoRA strength to \(shown) (now \(presetFmtNum(current)))",
                    selected: selected)
            }
        case nil:
            return []
        }
    }

    /// The prompt with choice `id` applied, revalidated against the graph as
    /// it stands now, or nil when the choice is unknown or its path no longer
    /// fits. Only the field the choice names changes.
    static func applyPreset(prompt: Prompt, bypassed: [String], id: String) -> Prompt? {
        var result = prompt
        func setValue(_ nodeId: String, _ key: String, _ value: JSONValue) -> Prompt? {
            guard var node = result[nodeId] else { return nil }
            node.inputs[key] = value
            result[nodeId] = node
            return result
        }
        switch presetDetect(prompt, bypassed: bypassed) {
        case .turbo(let first, let second):
            let target: String
            switch id {
            case "turbo-er_sde": target = "er_sde"
            case "turbo-euler_ancestral": target = "euler_ancestral"
            default: return nil
            }
            guard setValue(first, "sampler_name", .string(target)) != nil else { return nil }
            return setValue(second, "sampler_name", .string(target))
        case .aesthetic(let sampler):
            let steps: Double
            switch id {
            case "aesthetic-steps-24": steps = 24
            case "aesthetic-steps-28": steps = 28
            default: return nil
            }
            return setValue(sampler, "steps", .number(steps))
        case .janima(let second):
            let denoise: Double
            switch id {
            case "janima-denoise-035": denoise = 0.35
            case "janima-denoise-045": denoise = 0.45
            default: return nil
            }
            return setValue(second, "denoise", .number(denoise))
        case .krea(let manga):
            let strength: Double
            switch id {
            case "krea-manga-030": strength = 0.3
            case "krea-manga-055": strength = 0.55
            default: return nil
            }
            return setValue(manga, "strength_model", .number(strength))
        case nil:
            return nil
        }
    }
}

// MARK: - Control

struct Control: Identifiable, Equatable, Sendable {
    enum Kind: Sendable { case text, number, select, boolean, image, json }
    enum Group: String, Sendable { case prompt = "Prompt", referenceImages = "Reference images", image = "Image", sampling = "Sampling", other = "Other" }

    var id: String
    var nodeId: String
    var key: String
    var label: String
    var nodeTitle: String
    var kind: Kind
    var value: JSONValue
    var choices: [JSONValue]?
    var group: Group
    var min: Double?
    var max: Double?
    var step: Double?
}

extension Array {
    subscript(safe index: Int) -> Element? {
        indices.contains(index) ? self[index] : nil
    }
}

// MARK: - Validation

enum PromptValidator {
    /// API-format check mirroring `validatePrompt` in src/workflows.ts.
    static func validate(_ value: JSONValue) throws -> Prompt {
        _ = try CanonicalJSON.serialize(value)
        guard let object = value.objectValue, !object.isEmpty else {
            throw ComfyError.workflow("This is not a ComfyUI API workflow. Export \u{201C}API format\u{201D} from ComfyUI, or import an editor workflow.")
        }
        var prompt: [String: PromptNode] = [:]
        for (id, nodeValue) in object {
            guard let node = nodeValue.objectValue,
                  let classType = node["class_type"]?.stringValue, !classType.trimmingCharacters(in: .whitespaces).isEmpty,
                  let inputs = node["inputs"]?.objectValue else {
                throw ComfyError.workflow("This is not a ComfyUI API workflow. Export \u{201C}API format\u{201D} from ComfyUI, or import an editor workflow.")
            }
            let title = node["_meta"]?.objectValue?["title"]?.stringValue
            prompt[id] = PromptNode(classType: classType, inputs: inputs, title: title)
        }
        return prompt
    }
}

// MARK: - Prompt head (desktop `comfy-core/src/prompt_head.rs`)

/// A prompt in two parts: the workflow's head (its trigger, quality and rating tags, such as
/// "masterpiece, best quality, ..., safe," or "@sl0p, score_7,") and the subject written
/// after it. Switching workflows keeps the subject and takes the new workflow's head, so a
/// subject runs on another model with that model's own tags. Nothing is translated.
///
/// A workflow's own prompt is read with `templateHead`, which also accepts style triggers. A
/// draft is read with `split(_:known:)`: only the fixed quality and rating tags and tags from
/// some workflow's own head count, so a tag the person wrote is never taken for a head.
/// Tags split only at top-level commas: a weighted group is one tag. The same case table
/// (`crates/comfy-core/testdata/prompt_head_cases.json`) tests both apps.
enum PromptHead {
    static let headTags: Set<String> = [
        "masterpiece", "best quality", "high quality", "good quality", "normal quality",
        "amazing quality", "great quality", "very aesthetic", "aesthetic", "displeasing",
        "very displeasing", "absurdres", "highres", "ultra detailed", "ultra-detailed",
        "highly detailed", "newest", "recent", "mid", "early", "old", "oldest", "safe",
        "general", "sensitive", "questionable", "explicit", "nsfw", "sfw",
    ]
    /// Style triggers a workflow's own prompt may open with. Read only in templates.
    static let templateTriggers: Set<String> = ["manga_sketch", "full color illustration", "vibrant colors"]

    /// Top-level pieces of `text`, each with its comma (if any). Commas inside (), [] or {}
    /// and escaped characters don't split.
    static func pieces(_ text: Substring) -> [Substring] {
        var out: [Substring] = []
        var depth = 0
        var start = text.startIndex
        var escaped = false
        var i = text.startIndex
        while i < text.endIndex {
            let c = text[i]
            if escaped {
                escaped = false
            } else {
                switch c {
                case "\\": escaped = true
                case "(", "[", "{": depth += 1
                case ")", "]", "}": depth = max(depth - 1, 0)
                case "," where depth == 0:
                    out.append(text[start...i])
                    start = text.index(after: i)
                default: break
                }
            }
            i = text.index(after: i)
        }
        if start < text.endIndex { out.append(text[start...]) }
        return out
    }

    static func withoutComma(_ piece: Substring) -> Substring {
        piece.hasSuffix(",") ? piece.dropLast() : piece
    }

    /// The tag with outer brackets and a prompt weight removed, lowercased.
    static func bare(_ tag: Substring) -> String {
        var t = Substring(tag.trimmingCharacters(in: .whitespacesAndNewlines))
        while let first = t.first, let close: Character = ["(": ")", "[": "]", "{": "}"][first] {
            t = t.dropFirst()
            if t.last == close { t = t.dropLast() }
            t = Substring(t.trimmingCharacters(in: .whitespacesAndNewlines))
        }
        if let colon = t.lastIndex(of: ":"),
           Float(t[t.index(after: colon)...].trimmingCharacters(in: .whitespacesAndNewlines)) != nil {
            t = t[..<colon]
        }
        return t.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    }

    private static func fixedHeadTag(_ t: String) -> Bool {
        if t.hasPrefix("@") || t.hasPrefix("score_") || t.hasPrefix("rating:") || t.hasPrefix("rating_") || t.hasPrefix("source_") {
            return true
        }
        if t.hasPrefix("year ") {
            let year = t.dropFirst(5)
            return year.count == 4 && year.allSatisfy { $0.isASCII && $0.isNumber }
        }
        return headTags.contains(t)
    }

    static func headTag(_ tag: Substring, extra: (String) -> Bool) -> Bool {
        let t = bare(tag)
        if t.isEmpty { return false }
        if fixedHeadTag(t) || extra(t) { return true }
        // A weighted group is head text only when every tag inside it is.
        let inner = pieces(Substring(t))
        return inner.count > 1 && inner.allSatisfy {
            let p = bare(withoutComma($0))
            return !p.isEmpty && (fixedHeadTag(p) || extra(p))
        }
    }

    /// The tags of workflow heads, used when reading a draft's head.
    static func knownTags<S: Sequence>(_ heads: S) -> Set<String> where S.Element == String {
        var tags = Set<String>()
        for head in heads {
            for piece in pieces(Substring(head)) {
                let t = bare(withoutComma(piece))
                if !t.isEmpty { tags.insert(t) }
            }
        }
        return tags
    }

    /// Whether one comma separated tag is a fixed head tag.
    static func isHeadTag(_ tag: String) -> Bool {
        headTag(Substring(tag)) { _ in false }
    }

    static func headEnd(_ text: String, isHead: (Substring) -> Bool) -> String.Index {
        var end = text.startIndex
        var at = text.startIndex
        for piece in pieces(Substring(text)) {
            guard isHead(withoutComma(piece)) else { break }
            at = piece.endIndex
            var rest = at
            while rest < text.endIndex, text[rest].isWhitespace { rest = text.index(after: rest) }
            end = rest
            if !piece.hasSuffix(",") { break }
        }
        return end
    }

    private static func splitAt(_ text: String, _ end: String.Index) -> (head: String, subject: String) {
        var head = String(text[..<end])
        while let last = head.last, last.isWhitespace || last == "," { head.removeLast() }
        return (head.trimmingCharacters(in: .whitespacesAndNewlines),
                String(text[end...]).trimmingCharacters(in: .whitespacesAndNewlines))
    }

    /// A draft's head (without its trailing comma) and subject, both trimmed. `known` holds
    /// tags from workflow heads (`knownTags`).
    static func split(_ text: String, known: Set<String> = []) -> (head: String, subject: String) {
        splitAt(text, headEnd(text) { headTag($0) { known.contains($0) } })
    }

    /// The head of a workflow's own stored prompt: fixed head tags plus style triggers.
    static func templateHead(_ prompt: String) -> String {
        splitAt(prompt, headEnd(prompt) { headTag($0) { $0.hasSuffix(" style") || templateTriggers.contains($0) } }).head
    }

    /// What the prompt reads after switching from `draft` to a workflow whose own head is
    /// `targetHead`: that head, then the draft's subject. An empty draft gets the head alone.
    static func carry(_ draft: String, targetHead: String, known: Set<String>) -> String {
        let subject = split(draft, known: known).subject
        let head = targetHead.trimmingCharacters(in: .whitespacesAndNewlines)
        if head.isEmpty { return subject }
        if subject.isEmpty { return head }
        return "\(head), \(subject)"
    }

    // MARK: LoRA triggers (desktop `prompt_head::lora_trigger`)

    /// Trigger words of LoRAs the app knows, by a piece of the LoRA file name (lowercase).
    static let loraTriggers: [(part: String, trigger: String)] = [("bunnyslop", "@sl0p")]

    /// The head trigger a LoRA file brings, if the app knows one.
    static func loraTrigger(_ file: String) -> String? {
        let name = (file.split(whereSeparator: { $0 == "/" || $0 == "\\" }).last.map(String.init) ?? file).lowercased()
        return loraTriggers.first { name.contains($0.part) }?.trigger
    }

    /// `text` with `tag` taken out of its head. A tag only in the subject stays.
    static func removeHeadTag(_ text: String, tag: String, known: Set<String>) -> String {
        let want = bare(Substring(tag))
        let end = headEnd(text) { bare($0) == want || headTag($0) { known.contains($0) } }
        for piece in pieces(Substring(text)) {
            guard piece.startIndex < end else { break }
            guard bare(withoutComma(piece)) == want else { continue }
            var start = piece.startIndex
            while start < piece.endIndex, piece[start].isWhitespace { start = text.index(after: start) }
            var stop = piece.endIndex
            while stop < text.endIndex, text[stop].isWhitespace { stop = text.index(after: stop) }
            var before = String(text[..<start])
            if !piece.hasSuffix(","), !before.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                while let last = before.last, last.isWhitespace { before.removeLast() }
                while before.last == "," { before.removeLast() }
            }
            return before + String(text[stop...])
        }
        return text
    }

    /// `text` with `tag` opening its head, unless the head has it already.
    static func addHeadTag(_ text: String, tag: String, known: Set<String>) -> String {
        let want = bare(Substring(tag))
        let end = headEnd(text) { headTag($0) { known.contains($0) } }
        if pieces(text[..<end]).contains(where: { bare(withoutComma($0)) == want }) { return text }
        let rest = String(text.drop { $0.isWhitespace })
        return rest.isEmpty ? tag : "\(tag), \(rest)"
    }

    // MARK: Quick labels (desktop `composer::quick_label`)

    /// A workflow's label in the switcher: "JANIMA Anima - BunnySlop HiRes" shows its
    /// variant when another workflow shares the base, else its base. Other names show whole.
    static func quickLabel(_ name: String, among names: [String]) -> String {
        guard let range = name.range(of: " - ") else { return name }
        let base = name[..<range.lowerBound].trimmingCharacters(in: .whitespaces)
        let variant = name[range.upperBound...].trimmingCharacters(in: .whitespaces)
        let shared = names.filter {
            guard let r = $0.range(of: " - ") else { return false }
            return $0[..<r.lowerBound].trimmingCharacters(in: .whitespaces) == base
        }.count > 1
        if shared, !variant.isEmpty { return variant }
        return base.isEmpty ? name : base
    }
}
