import SwiftUI
import Combine

// MARK: - App state (mirrors the store in src/useStudio.ts)

@MainActor
@Observable
final class StudioModel {
    enum Connection: String, Sendable {
        case offline, connecting, connected
    }

    // Connection
    var serverURL: String
    var connection: Connection = .offline
    var stats: ServerStats?
    var helperInstalled = false

    // Workflow
    var workflowName: String = ""
    var workflow: Workflow?
    var workflowList: [String] = []
    var definitions: NodeDefinitions = [:]
    var controls: [Control] = []

    // Runs
    var queue = ComfyQueue()
    var results: [ResultItem] = []
    var progressPromptId: String?
    var progressValue: Double = 0
    var progressMax: Double = 0
    var progressNodeTitle: String?
    var runState: RunState = .idle
    var frames: [PreviewFrame] = []
    var latestImage: UIImage?
    var errorText: String?
    var auto = false
    var runCount = 1
    var seedMode: PromptTransform.SeedMode = .random

    enum RunState: Equatable, Sendable {
        case idle, queued, running, done, failed, stopped
    }

    var settings: Settings
    private var client: ComfyClient?
    private var socket: ComfySocket?
    private var refreshClock = Date.distantPast

    init(settings: Settings = .default) {
        self.settings = settings
        serverURL = settings.profiles.first { $0.id == settings.activeProfile }?.url ?? ""
        if let url = try? ComfyClient.normalizeServer(serverURL) {
            serverURL = url.absoluteString
        }
    }

    var serverName: String {
        settings.profiles.first { $0.id == settings.activeProfile }?.name ?? "My server"
    }

    var isRunning: Bool { runState == .running || runState == .queued }
    var progress: Double { progressMax > 0 ? progressValue / progressMax : 0 }

    // MARK: Connection

    private var connecting = false

    func connect() async {
        guard !serverURL.isEmpty, !connecting else { return }
        connecting = true
        defer { connecting = false }
        connection = .connecting
        runState = .idle
        results = []
        queue = ComfyQueue()
        errorText = nil
        do {
            let client = try ComfyClient(server: serverURL)
            self.client = client
            let stats = try await client.systemStats()
            self.stats = stats
            self.definitions = (try? await client.objectInfo()) ?? [:]
            helperInstalled = (try? await client.helperInstalled()) ?? false
            await loadWorkflows(client: client)
            let clientId = UUID().uuidString.lowercased()
            let socket = ComfySocket(server: client.server, clientId: clientId)
            self.socket = socket
            socket.onState = { [weak self] state in
                NSLog("ComfySocket: model onState %@", state.rawValue)
                Task { @MainActor in
                    switch state {
                    case .connected: self?.connection = .connected
                    case .reconnecting: if self?.connection == .connected { self?.connection = .connecting }
                    case .denied:
                        self?.connection = .offline
                        self?.errorText = "Authentication denied. Check the server access policy; the studio will not retry."
                    }
                }
            }
            socket.onEvent = { [weak self] event in
                Task { @MainActor in self?.handle(event) }
            }
            socket.onPreview = { [weak self] frame in
                Task { @MainActor in
                    guard var model = self else { return }
                    model.frames = (model.frames + [frame]).suffix(4)
                    if let comma = frame.dataURL.firstIndex(of: ","),
                       let data = Data(base64Encoded: String(frame.dataURL[frame.dataURL.index(after: comma)...])),
                       let image = UIImage(data: data) {
                        model.latestImage = image
                    }
                }
            }
            socket.connect()
            connection = .connected
            await refresh()
        } catch {
            connection = .offline
            errorText = (error as? ComfyError)?.errorDescription ?? error.localizedDescription
        }
    }

    func disconnect() {
        socket?.stop()
        socket = nil
        client = nil
        connection = .offline
        stats = nil
    }

    private func loadWorkflows(client: ComfyClient) async {
        // Mobile v1 reads server workflow files, read-only, matching the desktop listing.
        if let files = try? await client.listFiles(directory: "workflows") {
            workflowList = files.map { ComfyError.baseName($0) }.sorted()
        }
        if workflowName.isEmpty {
            workflowName = workflowList.first ?? ""
        }
        await loadWorkflow(name: workflowName)
    }

    /// Reads one server workflow JSON. Editor-format graphs convert to API prompts via the
    /// ported uiToPrompt; conversion issues mark the workflow unusable for running.
    func loadWorkflow(name: String) async {
        guard let client, !name.isEmpty else { return }
        guard let value = try? await client.readServerFile("workflows/\(name).json") else { return }
        var prompt: Prompt?
        var issues: [String] = []
        if let apiPrompt = try? PromptValidator.validate(value) {
            prompt = apiPrompt
        } else if let graph = EditorGraphConverter.isEditorGraph(value) {
            let converted = EditorGraphConverter.convert(graph, definitions: definitions)
            guard !converted.prompt.isEmpty else {
                NSLog("ComfySocket: workflow \(name) unconvertible: \(converted.issues.joined(separator: "; "))")
                return
            }
            prompt = converted.prompt
            issues = converted.issues
        }
        guard let prompt else { return }
        let workflow = Workflow(
            id: "server:\(client.server):\(name)", name: name, prompt: prompt,
            pinned: [], bypassed: [], updated: Date(), serverFile: "workflows/\(name).json"
        )
        self.workflow = workflow
        self.workflowName = name
        controls = PromptTransform.controlsFor(prompt, definitions: definitions)
        if !issues.isEmpty {
            NSLog("ComfySocket: workflow \(name) conversion issues: \(issues.joined(separator: "; "))")
        }
    }

    // MARK: Refresh

    func refresh() async {
        guard let client else { return }
        let now = Date()
        guard now.timeIntervalSince(refreshClock) > 1 else { return }
        refreshClock = now
        if let queue = try? await client.queue() {
            self.queue = queue
        }
        if let history = try? await client.history(maxItems: 200) {
            let results = PromptTransform.resultsFromHistory(history, server: client.server.absoluteString)
            withAnimation(Motion.snappy) {
                self.results = results
            }
        }
    }

    // MARK: Events (mirrors handler in src/useStudio.ts)

    private func handle(_ event: ComfyEvent) {
        switch event.type {
        case "execution_start":
            runState = .running
            progressValue = 0
            progressMax = 0
            progressNodeTitle = nil
            frames = []
            if let id = event.data["prompt_id"]?.stringValue { progressPromptId = id }
            Task { await refresh() }
        case "executing":
            if let node = event.data["node"]?.stringValue {
                progressNodeTitle = workflow.map { workflow in
                    workflow.prompt[node]?.title
                } ?? nil
            } else {
                progressNodeTitle = nil
            }
        case "progress":
            runState = .running
            progressValue = event.data["value"]?.numberValue ?? 0
            progressMax = event.data["max"]?.numberValue ?? 0
        case "preview":
            break // Frames arrive via onPreview.
        case "execution_success":
            runState = .done
            Task { await handleCompletion() }
        case "execution_error":
            runState = .failed
            let nodeType = event.data["node_type"]?.stringValue ?? "Workflow"
            let message = event.data["exception_message"]?.stringValue ?? "Execution failed."
            errorText = "\(nodeType): \(message)"
            Task { await refresh() }
        case "execution_interrupted":
            runState = .stopped
            Task { await refresh() }
        case "status", "executed":
            Task { await refresh() }
        default:
            break
        }
    }

    /// Replaces the live preview with the finished image of the newest result.
    private func showNewestResult() async {
        guard let client, let item = results.first(where: { $0.media == "image" && $0.promptId == progressPromptId })
                ?? results.first(where: { $0.media == "image" }) else { return }
        guard let data = try? await client.fetchAsset(item.asset), let image = UIImage(data: data) else { return }
        latestImage = image
    }

    private func handleCompletion() async {
        refreshClock = .distantPast
        await refresh()
        await showNewestResult()
        if auto, queue.queuePending.isEmpty, connection == .connected {
            await generate()
        }
    }

    // MARK: Generate (mirrors generate in src/useStudio.ts)

    func generate() async {
        guard let client, let workflow, connection == .connected else { return }
        var prompt = workflow.prompt
        prompt = PromptTransform.runPrompt(prompt, seedMode: seedMode, iteration: 0)
        prompt = (try? PromptTransform.bypassNodes(prompt, ids: workflow.bypassed, definitions: definitions)) ?? prompt
        prompt = PromptTransform.applyOutputMode(prompt, mode: settings.outputMode, workflowName: workflow.name)
        // ComfyUI only accepts canonical lowercase UUIDs; Swift's uuidString is uppercase.
        let promptId = UUID().uuidString.lowercased()
        let extra: [String: JSONValue] = [
            "studio_workflow": .string(workflow.name),
            "create_time": .number(Date().timeIntervalSince1970 * 1000),
            "preview_method": .string(settings.livePreview ? settings.previewMethod.rawValue : PreviewMethod.none.rawValue),
        ]
        do {
            runState = .queued
            _ = try await client.submit(SubmittedPrompt(
                prompt: prompt, clientId: socket?.clientId ?? UUID().uuidString.lowercased(),
                promptId: promptId, extraData: extra
            ))
        } catch {
            runState = .failed
            errorText = (error as? ComfyError)?.errorDescription ?? error.localizedDescription
            NSLog("ComfySocket: submit failed: %@", errorText ?? "")
        }
    }

    func stop() async {
        guard let client else { return }
        if runState == .running, let id = progressPromptId {
            try? await client.interrupt(promptId: id)
        } else if let id = queue.queuePending.first?.promptId {
            try? await client.deleteQueued(promptId: id)
        }
    }

    // MARK: Control editing

    func setValue(control: Control, value: JSONValue) {
        guard let workflow else { return }
        let prompt = PromptTransform.withInput(workflow.prompt, nodeId: control.nodeId, key: control.key, value: value)
        self.workflow?.prompt = prompt
        controls = PromptTransform.controlsFor(prompt, definitions: definitions)
    }

    func control(id: String) -> Control? {
        controls.first { $0.id == id }
    }

    /// Positive prompt text binding for the editor.
    var promptText: String {
        get { PromptTransform.promptText(workflow?.prompt ?? [:]) }
        set {
            guard let workflow else { return }
            if let control = controls.first(where: { $0.label == "Prompt" }) {
                setValue(control: control, value: .string(newValue))
            }
        }
    }

    var negativeText: String {
        get {
            if let control = controls.first(where: { $0.label == "Negative prompt" }), case .string(let text) = control.value {
                return text
            }
            return ""
        }
        set {
            if let control = controls.first(where: { $0.label == "Negative prompt" }) {
                setValue(control: control, value: .string(newValue))
            }
        }
    }
}
