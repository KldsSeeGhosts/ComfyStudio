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
    /// Set by Stop and clear queue so a batch still being submitted stops submitting.
    private var batchCancelled = false
    var seedMode: PromptTransform.SeedMode = .random

    // Tags
    var tags: [DanbooruTag] = []

    // Navigation
    var selectedTab = 0

    enum RunState: Equatable, Sendable {
        case idle, queued, running, done, failed, stopped
    }

    var settings: Settings {
        didSet {
            if settings != oldValue { SettingsStore.save(settings) }
        }
    }
    /// Local notifications for runs that finish while the app is in the background.
    let notifier = RunNotifier()
    /// Prompt ids this device submitted, so notifications only cover its own runs.
    private var submittedPromptIds: Set<String> = []
    private var client: ComfyClient?
    private var socket: ComfySocket?
    private var refreshClock = Date.distantPast
    /// The server the loaded results and workflow came from. Reconnecting to it keeps them.
    private var loadedServer: String?
    /// Set when the socket drops after it was up, so the next open catches up on what it missed.
    private var socketDropped = false
    /// The server refused this device. Coming back to the app does not retry on its own.
    private(set) var denied = false
    /// Runs this device started that finished or failed (to run or to queue), for haptics.
    private(set) var finishedRuns = 0
    private(set) var failedRuns = 0
    /// One id for the life of the app. ComfyUI sends a run's events to the client id it was
    /// queued with, so a reconnect must keep it or runs already waiting go silent.
    private let clientId = UUID().uuidString.lowercased()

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

    /// True while this app's run or any queued batch is still going, so a batch stays one Stop.
    var isRunning: Bool {
        runState == .running || runState == .queued || !queue.queueRunning.isEmpty || !queue.queuePending.isEmpty
    }
    var progress: Double { progressMax > 0 ? progressValue / progressMax : 0 }

    // MARK: Connection

    private var connecting = false

    func connect() async {
        guard !serverURL.isEmpty, !connecting else { return }
        connecting = true
        defer { connecting = false }
        connection = .connecting
        errorText = nil
        denied = false
        // The same server keeps the gallery and the prompt you were writing; only a new
        // server starts from nothing.
        let sameServer = loadedServer == serverURL
        if !sameServer {
            runState = .idle
            results = []
            queue = ComfyQueue()
            workflow = nil
            controls = []
            latestImage = nil
        }
        // An old socket left running would keep reconnecting and deliver every event twice,
        // so Auto would queue two runs for each one that finished.
        socket?.stop()
        socket = nil
        do {
            let client = try ComfyClient(server: serverURL)
            self.client = client
            let stats = try await client.systemStats()
            self.stats = stats
            self.definitions = (try? await client.objectInfo()) ?? [:]
            helperInstalled = (try? await client.helperInstalled()) ?? false
            Task { await loadTags() }
            await loadWorkflows(client: client, keepCurrent: sameServer && workflow != nil)
            loadedServer = serverURL
            let socket = ComfySocket(server: client.server, clientId: clientId)
            self.socket = socket
            socketDropped = false
            socket.onState = { [weak self, weak socket] state in
                NSLog("ComfySocket: model onState %@", state.rawValue)
                Task { @MainActor in
                    guard let self, let socket, self.socket === socket else { return }
                    self.socketStateChanged(state)
                }
            }
            socket.onEvent = { [weak self, weak socket] event in
                Task { @MainActor in
                    guard let self, let socket, self.socket === socket else { return }
                    self.handle(event)
                }
            }
            socket.onPreview = { [weak self, weak socket] frame in
                Task { @MainActor in
                    guard let self, let socket, self.socket === socket else { return }
                    self.frames = (self.frames + [frame]).suffix(4)
                    if let comma = frame.dataURL.firstIndex(of: ","),
                       let data = Data(base64Encoded: String(frame.dataURL[frame.dataURL.index(after: comma)...])),
                       let image = UIImage(data: data) {
                        self.latestImage = image
                    }
                }
            }
            socket.connect()
            connection = .connected
            await resync()
            await showNewestResult()
        } catch {
            connection = .offline
            errorText = (error as? ComfyError)?.errorDescription ?? error.localizedDescription
        }
    }

    private func socketStateChanged(_ state: ComfySocket.ConnectionState) {
        switch state {
        case .connected:
            connection = .connected
            if socketDropped {
                socketDropped = false
                Task { await resync() }
            }
        case .reconnecting:
            if connection == .connected {
                connection = .connecting
                socketDropped = true
                Task { await checkServerAfterDrop() }
            }
        case .denied:
            connection = .offline
            denied = true
            errorText = "Authentication denied. Check the server access policy; the studio will not retry."
        }
    }

    /// The socket only knows it lost the server, not why, and would keep retrying behind a
    /// "Connecting" label for good. Ask the server directly; if it can't be reached, show
    /// the reason and Retry instead. A brief drop reconnects on its own before this answers.
    private func checkServerAfterDrop() async {
        guard let client, let socket else { return }
        try? await Task.sleep(for: .seconds(2))
        guard self.socket === socket, connection == .connecting else { return }
        do {
            _ = try await client.systemStats()
        } catch {
            guard self.socket === socket, connection == .connecting else { return }
            socket.stop()
            self.socket = nil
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

    /// `keepCurrent` leaves the loaded workflow alone, with its edited prompt and settings.
    private func loadWorkflows(client: ComfyClient, keepCurrent: Bool = false) async {
        // Mobile v1 reads server workflow files, read-only, matching the desktop listing.
        if let files = try? await client.listFiles(directory: "workflows") {
            workflowList = files.map { ComfyError.baseName($0) }.sorted()
        }
        if keepCurrent { return }
        if workflowName.isEmpty || (!workflowList.isEmpty && !workflowList.contains(workflowName)) {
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

    /// Pull to refresh: skips the one second throttle the socket events use.
    func refreshNow() async {
        refreshClock = .distantPast
        await refresh()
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
            // The submit-time status event used up the refresh window; the queue must show this run.
            refreshClock = .distantPast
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
            let finishedId = event.data["prompt_id"]?.stringValue ?? progressPromptId
            Task { await handleCompletion(promptId: finishedId) }
        case "execution_error":
            runState = .failed
            // Auto would otherwise stay lit with nothing left to queue it.
            auto = false
            if let id = event.data["prompt_id"]?.stringValue, submittedPromptIds.remove(id) != nil {
                failedRuns += 1
            }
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

    private func handleCompletion(promptId: String?) async {
        refreshClock = .distantPast
        await refresh()
        await showNewestResult()
        if let promptId, submittedPromptIds.remove(promptId) != nil {
            finishedRuns += 1
            await notifyFinished(promptId: promptId)
        }
        // `runState` is `.queued` while a generate is already submitting (from a resync
        // running at the same time), so Auto never queues two runs for one.
        if auto, queue.queuePending.isEmpty, runState != .queued, connection == .connected {
            await generate()
        }
        // After Auto has queued the next run, so its background time is not cut short.
        if !isRunning { notifier.endBackgroundTime() }
    }

    // MARK: Generate (mirrors generate in src/useStudio.ts)

    func generate() async {
        guard let client, let workflow, connection == .connected else { return }
        let count = max(1, runCount)
        // The permission prompt comes with the first Generate, where its purpose is clear.
        if settings.notifyWhenDone { Task { await notifier.requestAuthorization() } }
        runState = .queued
        batchCancelled = false
        for iteration in 0..<count {
            if batchCancelled { break }
            var prompt = workflow.prompt
            prompt = PromptTransform.runPrompt(prompt, seedMode: seedMode, iteration: iteration)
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
                _ = try await client.submit(SubmittedPrompt(
                    prompt: prompt, clientId: clientId,
                    promptId: promptId, extraData: extra
                ))
                // Stop and clear queue arrived while this submit was in flight.
                if batchCancelled {
                    try? await client.deleteQueued(promptId: promptId)
                } else {
                    submittedPromptIds.insert(promptId)
                }
            } catch {
                runState = .failed
                // Otherwise every reconnect and return to the app would submit again.
                auto = false
                failedRuns += 1
                errorText = (error as? ComfyError)?.errorDescription ?? error.localizedDescription
                NSLog("ComfySocket: submit failed: %@", errorText ?? "")
                return
            }
        }
        // +1 each run: the next batch continues after the last seed used.
        if seedMode == .increment, let prompt = self.workflow?.prompt {
            self.workflow?.prompt = PromptTransform.runPrompt(prompt, seedMode: .increment, iteration: count)
            controls = PromptTransform.controlsFor(self.workflow?.prompt ?? prompt, definitions: definitions)
        }
    }

    /// Stops the current run. Auto goes off too: Stop means stop, not skip to the next one.
    func stop() async {
        guard let client else { return }
        auto = false
        if runState == .running, let id = progressPromptId {
            try? await client.interrupt(promptId: id)
        } else if let id = queue.queuePending.first?.promptId {
            try? await client.deleteQueued(promptId: id)
        }
    }

    /// Cancels one queue entry: interrupts it when running, removes it when waiting.
    func cancel(promptId: String) async {
        guard let client else { return }
        if queue.queueRunning.contains(where: { $0.promptId == promptId }) {
            try? await client.interrupt(promptId: promptId)
        } else {
            try? await client.deleteQueued(promptId: promptId)
        }
        refreshClock = .distantPast
        await refresh()
    }

    /// Stops the running run and removes everything waiting.
    func stopAll() async {
        guard let client else { return }
        batchCancelled = true
        auto = false
        for run in queue.queuePending {
            try? await client.deleteQueued(promptId: run.promptId)
        }
        if let id = queue.queueRunning.first?.promptId ?? progressPromptId {
            try? await client.interrupt(promptId: id)
        }
        refreshClock = .distantPast
        await refresh()
    }

    // MARK: Result media

    /// Downscaled image for lists and the viewer's first paint, cached in memory.
    func thumbnail(for result: ResultItem, maxPixel: CGFloat = 240) async -> UIImage? {
        let key = "\(result.id)@\(Int(maxPixel))"
        if let cached = ResultImageCache.shared.image(for: key) { return cached }
        guard let data = await originalData(for: result),
              let image = await Task.detached(priority: .userInitiated, operation: {
                  ImageDecoding.downsample(data, maxPixel: maxPixel)
              }).value else { return nil }
        ResultImageCache.shared.store(image, for: key)
        return image
    }

    /// The original file bytes, used for full-size viewing, Save to Photos and Share.
    func originalData(for result: ResultItem) async -> Data? {
        if let cached = ResultImageCache.shared.data(for: result.id) { return cached }
        guard let client, let data = try? await client.fetchAsset(result.asset) else { return nil }
        ResultImageCache.shared.store(data, for: result.id)
        return data
    }

    /// True when this result may be deleted through the server helper.
    func canDelete(_ result: ResultItem) -> Bool {
        helperInstalled && result.byStudio && ["output", "temp"].contains(result.asset.type)
    }

    func delete(_ result: ResultItem) async throws {
        guard let client, canDelete(result) else { return }
        try await client.deleteGeneratedFile(result.asset, promptId: result.promptId)
        ResultImageCache.shared.remove(prefix: result.id)
        withAnimation(Motion.snappy) {
            results.removeAll { $0.id == result.id }
        }
        refreshClock = .distantPast
        await refresh()
    }

    // MARK: Leaving and returning (notifications)

    /// The app moved to the background. While a run is going, ask iOS for the short extra
    /// time it allows so the socket can still see the run finish and post a notification.
    func didEnterBackground() {
        guard isRunning, settings.notifyWhenDone else { return }
        notifier.beginBackgroundTime()
    }

    /// Back in the foreground: clear the waiting notification and catch up on anything the
    /// suspended socket missed, so a run that finished meanwhile does not still read as running.
    /// A connection that failed earlier (Tailscale off, the PC asleep) is tried again.
    func didBecomeActive() async {
        notifier.endBackgroundTime()
        notifier.clearDelivered()
        guard !serverURL.isEmpty else { return }
        if client == nil || connection == .offline {
            if !denied { await connect() }
            return
        }
        socket?.reconnectNow()
        await resync()
    }

    /// Reads the queue and history again and settles the run state against them. Used after
    /// the socket was away (a dropped connection, the app in the background), when its
    /// finished and failed events may never have arrived.
    private func resync() async {
        guard client != nil else { return }
        refreshClock = .distantPast
        await refresh()
        if (runState == .running || runState == .queued), queue.queueRunning.isEmpty, queue.queuePending.isEmpty {
            runState = .done
            progressValue = 0
            progressMax = 0
            frames = []
            await showNewestResult()
        }
        // Runs that finished while the socket was away are no longer this session's to report.
        let live = Set(queue.queueRunning.map(\.promptId) + queue.queuePending.map(\.promptId))
        submittedPromptIds.formIntersection(live)
        // Auto waits for a finished event to queue the next run; if that event was missed,
        // the loop would stop here without a word.
        if auto, !isRunning, connection == .connected {
            await generate()
        }
    }

    private func notifyFinished(promptId: String) async {
        // In the foreground the result is on screen; skip the extra image fetch.
        guard settings.notifyWhenDone, UIApplication.shared.applicationState != .active else { return }
        // Count what the run actually produced: a batch makes several images, and a run can
        // also end with no image at all (a video, a text output, or nothing saved).
        let outputs = results.filter { $0.promptId == promptId }
        let images = outputs.filter { $0.media == "image" }
        var image: UIImage?
        if let first = images.first { image = await self.thumbnail(for: first, maxPixel: 480) }
        let remaining = queue.queueRunning.count + queue.queuePending.count
        await notifier.runFinished(
            workflow: workflow?.name ?? workflowName,
            prompt: outputs.first?.title,
            images: images.count,
            otherOutputs: outputs.count - images.count,
            image: image,
            remaining: remaining
        )
    }

    // MARK: Tags

    func loadTags() async {
        guard settings.tagSuggestions, tags.isEmpty, let client else { return }
        guard let csv = try? await client.tagCsv() else { return }
        let parsed = await Task.detached { TagIndex.parse(csv: csv) }.value
        tags = parsed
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

    /// The prompt an image was made with. History titles a result with its prompt, or with
    /// the file name when the run had no prompt text.
    func promptText(of result: ResultItem) -> String? {
        let text = result.title.trimmingCharacters(in: .whitespacesAndNewlines)
        return text.isEmpty || result.title == result.asset.filename ? nil : result.title
    }

    /// Puts an earlier image's prompt back in the composer, ready to run again or change.
    @discardableResult
    func reusePrompt(of result: ResultItem) -> Bool {
        guard let text = promptText(of: result), let control = ComposerPrompt.main(controls) else { return false }
        setValue(control: control, value: .string(text))
        return true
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
