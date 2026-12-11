import Foundation

// MARK: - Core types (mirrors src/types.ts)

struct PromptNode: Equatable, Codable, Hashable, Sendable {
    var classType: String
    var inputs: [String: JSONValue]
    var title: String?

    enum CodingKeys: String, CodingKey {
        case classType = "class_type"
        case inputs
        case title = "_meta"
    }

    init(classType: String, inputs: [String: JSONValue], title: String? = nil) {
        self.classType = classType
        self.inputs = inputs
        self.title = title
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        classType = try container.decode(String.self, forKey: .classType)
        inputs = try container.decode([String: JSONValue].self, forKey: .inputs)
        if let meta = try? container.decode([String: JSONValue].self, forKey: .title) {
            title = meta["title"]?.stringValue
        }
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        var object: [String: JSONValue] = [
            "class_type": .string(classType),
            "inputs": .object(inputs),
        ]
        if let title {
            object["_meta"] = .object(["title": .string(title)])
        }
        try container.encode(JSONValue.object(object))
    }

    var json: JSONValue {
        var object: [String: JSONValue] = ["class_type": .string(classType), "inputs": .object(inputs)]
        if let title { object["_meta"] = .object(["title": .string(title)]) }
        return .object(object)
    }
}

/// An API-format prompt: node id → node.
typealias Prompt = [String: PromptNode]

func promptJSON(_ prompt: Prompt) -> JSONValue {
    .object(prompt.mapValues { $0.json })
}

struct Asset: Equatable, Hashable, Codable, Sendable {
    var filename: String
    var subfolder: String
    var type: String
}

enum OutputMode: String, Codable, Sendable {
    case workflow, save, preview
}

enum PreviewMethod: String, Codable, Sendable {
    case auto, latent2rgb, taesd, none
}

enum TagStyle: String, Codable, Sendable {
    case spaces, underscores
}

struct ServerProfile: Identifiable, Equatable, Codable, Sendable {
    var id: String
    var name: String
    var url: String
    var ssh: String?
    var service: String?
}

struct Settings: Equatable, Codable, Sendable {
    var profiles: [ServerProfile]
    var activeProfile: String
    var cacheMb: Int
    var previewMethod: PreviewMethod
    var livePreview: Bool
    var outputMode: OutputMode
    var tagSuggestions: Bool
    var tagStyle: TagStyle
    /// Post a local notification when a run this device queued finishes while the app is away.
    var notifyWhenDone: Bool

    static let `default` = Settings(
        profiles: [ServerProfile(id: "ios", name: "My server", url: "", ssh: nil, service: nil)],
        activeProfile: "ios", cacheMb: 256, previewMethod: .auto, livePreview: true,
        outputMode: .workflow, tagSuggestions: true, tagStyle: .spaces, notifyWhenDone: true
    )

    init(profiles: [ServerProfile], activeProfile: String, cacheMb: Int, previewMethod: PreviewMethod,
         livePreview: Bool, outputMode: OutputMode, tagSuggestions: Bool, tagStyle: TagStyle,
         notifyWhenDone: Bool) {
        self.profiles = profiles
        self.activeProfile = activeProfile
        self.cacheMb = cacheMb
        self.previewMethod = previewMethod
        self.livePreview = livePreview
        self.outputMode = outputMode
        self.tagSuggestions = tagSuggestions
        self.tagStyle = tagStyle
        self.notifyWhenDone = notifyWhenDone
    }

    /// Missing or unreadable keys fall back to the defaults, so a stored file from an older
    /// build still loads after a field is added.
    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let fallback = Settings.default
        let profiles = (try? container.decode([ServerProfile].self, forKey: .profiles)) ?? []
        self.profiles = profiles.isEmpty ? fallback.profiles : profiles
        activeProfile = (try? container.decode(String.self, forKey: .activeProfile)) ?? self.profiles[0].id
        cacheMb = (try? container.decode(Int.self, forKey: .cacheMb)) ?? fallback.cacheMb
        previewMethod = (try? container.decode(PreviewMethod.self, forKey: .previewMethod)) ?? fallback.previewMethod
        livePreview = (try? container.decode(Bool.self, forKey: .livePreview)) ?? fallback.livePreview
        outputMode = (try? container.decode(OutputMode.self, forKey: .outputMode)) ?? fallback.outputMode
        tagSuggestions = (try? container.decode(Bool.self, forKey: .tagSuggestions)) ?? fallback.tagSuggestions
        tagStyle = (try? container.decode(TagStyle.self, forKey: .tagStyle)) ?? fallback.tagStyle
        notifyWhenDone = (try? container.decode(Bool.self, forKey: .notifyWhenDone)) ?? fallback.notifyWhenDone
    }
}

/// Keeps Settings on the device (server address and name, generation and prompt options).
/// Only URLs and names are stored; ComfyClient already rejects credentials in URLs.
enum SettingsStore {
    private static let key = "comfy-studio.settings.v1"

    static func load(from defaults: UserDefaults = .standard) -> Settings {
        guard let data = defaults.data(forKey: key),
              let settings = try? JSONDecoder().decode(Settings.self, from: data) else { return .default }
        return settings
    }

    static func save(_ settings: Settings, to defaults: UserDefaults = .standard) {
        guard let data = try? JSONEncoder().encode(settings) else { return }
        defaults.set(data, forKey: key)
    }
}

// MARK: - Server responses

struct ComfyQueue: Equatable, Codable, Sendable {
    var queueRunning: [QueueItem]
    var queuePending: [QueueItem]

    enum CodingKeys: String, CodingKey {
        case queueRunning = "queue_running"
        case queuePending = "queue_pending"
    }

    init(queueRunning: [QueueItem] = [], queuePending: [QueueItem] = []) {
        self.queueRunning = queueRunning
        self.queuePending = queuePending
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        queueRunning = (try? container.decode([QueueItem].self, forKey: .queueRunning)) ?? []
        queuePending = (try? container.decode([QueueItem].self, forKey: .queuePending)) ?? []
    }
}

/// `[number, prompt_id, prompt, extra_data, messages?]`
struct QueueItem: Equatable, Sendable {
    var number: Double
    var promptId: String
    var prompt: Prompt
    var extra: [String: JSONValue]

    var json: JSONValue {
        .array([.number(number), .string(promptId), promptJSON(prompt), .object(extra)])
    }
}

extension QueueItem: Codable {
    init(from decoder: Decoder) throws {
        var array = try decoder.unkeyedContainer()
        number = (try? array.decode(Double.self)) ?? 0
        promptId = (try? array.decode(String.self)) ?? ""
        prompt = (try? array.decode([String: PromptNode].self)) ?? [:]
        extra = (try? array.decode([String: JSONValue].self)) ?? [:]
        _ = array
    }

    func encode(to encoder: Encoder) throws {
        var array = encoder.unkeyedContainer()
        try array.encode(number)
        try array.encode(promptId)
        try array.encode(prompt)
        try array.encode(extra)
    }
}

struct HistoryEntry: Codable, Sendable {
    var prompt: QueueItem?
    var outputs: [String: JSONValue]?
    var status: Status?

    struct Status: Codable, Sendable {
        var statusStr: String?
        var completed: Bool?
        var messages: [JSONValue]?

        enum CodingKeys: String, CodingKey {
            case statusStr = "status_str"
            case completed
            case messages
        }
    }
}

struct SubmittedPrompt: Encodable, Sendable {
    var prompt: Prompt
    var clientId: String
    var promptId: String
    var extraData: [String: JSONValue]

    enum CodingKeys: String, CodingKey {
        case prompt
        case clientId = "client_id"
        case promptId = "prompt_id"
        case extraData = "extra_data"
    }
}

struct ServerStats: Codable, Sendable {
    struct System: Codable, Sendable {
        var os: String?
        var comfyuiVersion: String?
        var ramTotal: Double?
        var ramFree: Double?

        enum CodingKeys: String, CodingKey {
            case os
            case comfyuiVersion = "comfyui_version"
            case ramTotal = "ram_total"
            case ramFree = "ram_free"
        }
    }
    struct Device: Codable, Sendable {
        var name: String?
        var type: String?
        var vramTotal: Double?
        var vramFree: Double?

        enum CodingKeys: String, CodingKey {
            case name, type
            case vramTotal = "vram_total"
            case vramFree = "vram_free"
        }
    }
    var system: System?
    var devices: [Device]?
}

struct NodeDefinition: Codable, Sendable {
    struct InputSpec: Codable, Sendable {
        var required: [String: [JSONValue]]?
        var optional: [String: [JSONValue]]?

        enum CodingKeys: String, CodingKey {
            case required, optional
        }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            required = (try? container.decode([String: [JSONValue]].self, forKey: .required)) ?? [:]
            optional = (try? container.decode([String: [JSONValue]].self, forKey: .optional)) ?? [:]
        }
    }

    var displayName: String?
    var category: String?
    var input: InputSpec?
    /// `{"required": [names...], "optional": [names...]}` — the declared input order, which
    /// `widgets_values` arrays are positional against.
    var inputOrder: [String: [String]]?
    var outputNode: Bool?
    var output: [String]?

    enum CodingKeys: String, CodingKey {
        case displayName = "display_name"
        case category
        case input
        case inputOrder = "input_order"
        case outputNode = "output_node"
        case output
    }

    /// Reads `/object_info` one node at a time, mirroring `parse_node_definitions` in
    /// the desktop core, so one custom node with an unusual shape does not hide every
    /// other node. Returns the definitions that decoded and how many nodes were skipped.
    static func parseDefinitions(_ value: JSONValue) -> (definitions: NodeDefinitions, skipped: Int) {
        guard let map = value.objectValue else { return ([:], 0) }
        var definitions: NodeDefinitions = [:]
        var skipped = 0
        for (name, node) in map {
            guard let normalized = normalized(node),
                  let data = try? Data(CanonicalJSON.serialize(.object(normalized)).utf8),
                  let definition = try? JSONDecoder().decode(NodeDefinition.self, from: data) else {
                skipped += 1
                continue
            }
            definitions[name] = definition
        }
        return (definitions, skipped)
    }

    /// The node object with the shapes the typed fields cannot hold taken out or
    /// replaced, field by field, so valid neighbors survive a bad entry.
    private static func normalized(_ value: JSONValue) -> [String: JSONValue]? {
        guard var node = value.objectValue else { return nil }
        for key in ["output", "output_name"] {
            switch node[key] {
            case .array(let items):
                // A combo list among the outputs: the type is a combo either way,
                // and replacing in place keeps every other slot at its index.
                node[key] = .array(items.map { $0.stringValue != nil ? $0 : .string("COMBO") })
            case .string:
                node[key] = .array([node[key]!])
            case .some:
                node[key] = nil
            case nil:
                break
            }
        }
        for key in ["display_name", "category", "description"] {
            if let field = node[key], field.stringValue == nil {
                node[key] = nil
            }
        }
        if let field = node["output_node"], field.boolValue == nil {
            node["output_node"] = .bool(field.numberValue == 1)
        }
        switch node["input"] {
        case .object(var input):
            for part in ["required", "optional"] {
                switch input[part] {
                case .object(let specs):
                    // Keep the entries the typed spec can hold and drop only the rest.
                    input[part] = .object(specs.filter { $0.value.arrayValue != nil })
                case .some:
                    input[part] = nil
                case nil:
                    break
                }
            }
            node["input"] = .object(input)
        case .some:
            node["input"] = nil
        case nil:
            break
        }
        switch node["input_order"] {
        case .object(let order):
            var cleaned: [String: JSONValue] = [:]
            for (key, field) in order {
                if case .array(let items) = field {
                    cleaned[key] = .array(items.filter { $0.stringValue != nil })
                }
            }
            node["input_order"] = .object(cleaned)
        case .some:
            node["input_order"] = nil
        case nil:
            break
        }
        return node
    }
}

typealias NodeDefinitions = [String: NodeDefinition]

// MARK: - Workflow

struct Workflow: Identifiable, Equatable, Sendable {
    var id: String
    var name: String
    var prompt: Prompt
    var pinned: [String]
    /// Node ids left out of runs, such as a LoRA set to None.
    var bypassed: [String]
    var updated: Date
    var serverFile: String?
    var syncedHash: String?
    var serverRevision: String?

    func hashState() throws -> String {
        if let serverFile, serverFile.hasPrefix("comfy-studio/recipes/") {
            return try SavedState.signature(.object([
                "prompt": promptJSON(prompt),
                "pinned": .array(pinned.sorted().map(JSONValue.string)),
                "bypassed": .array(bypassed.sorted().map(JSONValue.string)),
            ]))
        }
        return try SavedState.signature(promptJSON(prompt))
    }
}

/// The workflow exactly as last read from the server, kept apart from the mutable
/// draft the person edits. Run as saved submits this graph unchanged. A conversion
/// with issues still gives a baseline for reset and edit diffs, but it is never
/// offered as an exact replay.
struct SavedGraphBaseline: Equatable, Sendable {
    var prompt: Prompt
    var bypassed: [String]
    var conversionIssues: [String]
    var workflowName: String
    /// The server the graph was read from (`client.server` absolute string).
    var serverKey: String

    var isExactReplayable: Bool {
        conversionIssues.isEmpty && !prompt.isEmpty && !PromptTransform.hasSeedPrecisionRisk(prompt)
    }
}

/// What the next normal Generate would submit, in words for the run row. Built from
/// the prepared graph, so bypassed LoRAs are absent and the output mode is applied.
struct EffectiveRunSettings: Equatable, Sendable {
    var promptText: String
    var negativeText: String?
    var model: String?
    var size: String?
    var samplers: [String]
    var loras: [String]
    var seedMode: PromptTransform.SeedMode
}

// MARK: - Results

struct ResultItem: Identifiable, Equatable, Sendable {
    var id: String
    var promptId: String
    var nodeId: String
    var asset: Asset
    var title: String
    var workflow: String
    var created: Date
    var duration: Double?
    var media: String
    var byStudio: Bool
    var prompt: Prompt
    /// The server's queue number for the run, which breaks ties in `created`.
    var queueNumber: Double = 0

    /// Newest first, and the same order on every refresh: submit time, then the server's queue
    /// number, then the file name (ComfyUI's save counter grows), then the id. History arrives
    /// as a dictionary, so without the tie-breaks a batch's images landed in a random order.
    static func newestFirst(_ a: ResultItem, _ b: ResultItem) -> Bool {
        if a.created != b.created { return a.created > b.created }
        if a.queueNumber != b.queueNumber { return a.queueNumber > b.queueNumber }
        if a.asset.filename != b.asset.filename {
            return a.asset.filename.localizedStandardCompare(b.asset.filename) == .orderedDescending
        }
        return a.id > b.id
    }
}

// MARK: - Recipes

struct RecipeFile: Codable, Sendable {
    var format: String
    var version: Int
    var name: String
    var saved: String
    var prompt: Prompt
    var pinned: [String]
    var bypassed: [String]?
    var basedOn: String?

    enum CodingKeys: String, CodingKey {
        case format, version, name, saved, prompt, pinned, bypassed
        case basedOn = "basedOn"
    }

    init(workflow: Workflow, name: String) {
        format = "comfy-studio-recipe"
        version = 1
        self.name = name
        saved = ISO8601DateFormatter().string(from: Date())
        prompt = workflow.prompt
        pinned = workflow.pinned
        bypassed = workflow.bypassed.isEmpty ? nil : workflow.bypassed
        basedOn = workflow.serverFile
    }
}
