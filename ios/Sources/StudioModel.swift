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
    /// Page id of the live run in the viewer, ahead of every finished image.
    static let livePageId = "live-preview"
    /// Snapshot of the draft at submit time, so the run row can name what the next run changes.
    private(set) var runningSnapshotPrompt: Prompt?
    private(set) var runningSnapshotWorkflow = ""
    private var runSnapshotRevision = 0
    /// Bumped by every draft edit (prompt, Avoid, controls, workflow, reuse).
    private(set) var draftRevision = 0
    private var diffCacheKey = ""
    private var diffCache: [String] = []
    /// When the Prompt or Avoid field last changed, for the Auto typing pause.
    private(set) var lastPromptEditAt: Date?
    /// True while Auto waits for typing to pause before queuing the next run.
    var autoWaitingForTyping = false
    /// Avoid text kept aside while the active workflow has no negative prompt field.
    private var storedAvoidDraft: String?

    /// Why a result picture could not be loaded: the file is gone, or the fetch failed.
    enum AssetFailure: Equatable, Sendable {
        case missing
        case failed(String)
    }

    private(set) var assetFailures: [String: AssetFailure] = [:]
    private var retryTokens: [String: Int] = [:]
    /// Results removed from local history ("File missing" state). The server file is untouched;
    /// a refresh filters these out so the removal sticks.
    private var removedResultIds: Set<String> = []
    /// Set by Stop and clear queue so a batch still being submitted stops submitting.
    private var batchCancelled = false
    var seedMode: PromptTransform.SeedMode = .random

    // Tags
    enum TagAvailability { case idle, loading, ready, unavailable, failed }
    private(set) var tags: [DanbooruTag] = []
    private(set) var tagAvailability: TagAvailability = .idle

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
    private var socketState: ComfySocket.ConnectionState?
    private var recoveryTask: Task<Void, Never>?
    private var initialConnection: CheckedContinuation<Void, Never>?
    private var refreshClock = Date.distantPast
    private var queueRevision = 0
    /// The server the loaded results and workflow came from. Reconnecting to it keeps them.
    private var loadedServer: String?
    private var submitting = false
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
        let sameServer = loadedServer == serverURL
        if sameServer, connection != .connected, let socket, let socketState {
            // Retry should keep the socket's backoff alive if the server is still down.
            if connection == .offline {
                connection = .connecting
                socketStateChanged(socketState, retry: true)
            }
            socket.reconnectNow()
            return
        }
        connecting = true
        connection = .connecting
        errorText = nil
        denied = false
        // The same server keeps the gallery and the prompt you were writing; only a new
        // server starts from nothing.
        if !sameServer {
            runState = .idle
            results = []
            queue = ComfyQueue()
            workflow = nil
            controls = []
            latestImage = nil
        }
        tags = []
        tagAvailability = .idle
        // An old socket left running would keep reconnecting and deliver every event twice,
        // so Auto would queue two runs for each one that finished.
        stopSocket()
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
            await withCheckedContinuation { continuation in
                connecting = false
                initialConnection = continuation
                socketStateChanged(.reconnecting)
                socket.connect()
            }
        } catch {
            connecting = false
            reportConnectionFailure(error)
        }
    }

    private func socketStateChanged(_ state: ComfySocket.ConnectionState, retry: Bool = false) {
        guard retry || socketState != state else { return }
        socketState = state
        recoveryTask?.cancel()
        switch state {
        case .connected:
            recoveryTask = Task { [weak self] in await self?.catchUpAfterSocketOpen() }
        case .reconnecting:
            if connection == .connected { connection = .connecting }
            recoveryTask = Task { [weak self] in await self?.checkServerAfterDrop() }
        case .denied:
            goOffline("Authentication denied. Check the server access policy. The studio will not retry.", denied: true)
        }
    }

    /// Give a brief drop time to recover, then explain the outage while socket backoff continues.
    private func checkServerAfterDrop() async {
        guard let client else { return }
        do {
            try await Task.sleep(for: .seconds(2))
            _ = try await client.systemStats(timeout: 5)
            try Task.checkCancellation()
            goOffline("ComfyUI responds over HTTP, but its live connection is unavailable.")
        } catch {
            guard !Task.isCancelled else { return }
            reportConnectionFailure(error)
        }
    }

    /// A live socket can return before HTTP. Keep the last gallery and wait for a fresh queue
    /// and history before letting Auto decide whether to submit.
    private func catchUpAfterSocketOpen() async {
        guard let client else { return }
        var delay = 1
        while !Task.isCancelled {
            do {
                let revision = queueRevision
                let history = try await client.history(maxItems: 200)
                let queue = try await client.queue()
                try Task.checkCancellation()
                // A run can finish while these requests are in flight. Retry the snapshot
                // when a live event says it may already be stale.
                guard queueRevision == revision else { continue }
                self.queue = queue
                updateResults(history, client: client)
                refreshClock = Date()
                connection = .connected
                errorText = nil
                if tagAvailability == .failed { Task { await loadTags() } }
                finishInitialConnection()
                await settleRunState(showNewest: true)
                return
            } catch {
                guard !Task.isCancelled else { return }
                reportConnectionFailure(error)
                if denied { return }
                try? await Task.sleep(for: .seconds(delay))
                delay = min(delay * 2, 15)
            }
        }
    }

    private func reportConnectionFailure(_ error: Error) {
        let comfyError = error as? ComfyError
        let status = comfyError?.httpStatus
        var message = comfyError?.errorDescription ?? error.localizedDescription
        if let status, message.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            message = "ComfyUI returned HTTP \(status)."
        }
        goOffline(message, denied: status == 401 || status == 403)
    }

    private func goOffline(_ message: String, denied: Bool = false) {
        self.denied = denied
        if denied { stopSocket() }
        connection = .offline
        errorText = message
        finishInitialConnection()
    }

    private func finishInitialConnection() {
        initialConnection?.resume()
        initialConnection = nil
    }

    private func stopSocket() {
        recoveryTask?.cancel()
        recoveryTask = nil
        socket?.stop()
        socket = nil
        socketState = nil
        finishInitialConnection()
    }

    func disconnect() {
        stopSocket()
        client = nil
        connection = .offline
        stats = nil
        tags = []
        tagAvailability = .idle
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
    /// Prompt and Avoid carry over from the current draft (brief 4.4): switching workflow or
    /// model never drops what the user typed. Avoid with nowhere to go is kept aside and
    /// restored when a workflow with a negative prompt is selected again. The selected take
    /// and the gallery are untouched.
    func loadWorkflow(name: String) async {
        guard let client, !name.isEmpty else { return }
        let keptPrompt = promptText
        let keptNegative = negativeText
        let hasPromptDraft = !keptPrompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        let hasAvoidDraft = !keptNegative.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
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
        if hasPromptDraft, let control = ComposerPrompt.main(controls) {
            setValue(control: control, value: .string(keptPrompt))
        }
        if let negative = controls.first(where: { $0.label == "Negative prompt" }) {
            if hasAvoidDraft {
                setValue(control: negative, value: .string(keptNegative))
            } else if let stored = storedAvoidDraft, !stored.isEmpty {
                setValue(control: negative, value: .string(stored))
                storedAvoidDraft = nil
            }
        } else if hasAvoidDraft {
            storedAvoidDraft = keptNegative
        }
        draftRevision += 1
        if !issues.isEmpty {
            NSLog("ComfySocket: workflow \(name) conversion issues: \(issues.joined(separator: "; "))")
        }
    }

    // MARK: Refresh

    @discardableResult
    func refresh() async -> Bool {
        guard let client, connection == .connected else { return false }
        let now = Date()
        guard now.timeIntervalSince(refreshClock) > 1 else { return false }
        refreshClock = now
        let queue = try? await client.queue()
        guard !Task.isCancelled, self.client === client, connection == .connected,
              refreshClock == now else { return false }
        if let queue { self.queue = queue }
        let history = try? await client.history(maxItems: 200)
        guard !Task.isCancelled, self.client === client, connection == .connected,
              refreshClock == now else { return false }
        if let history { updateResults(history, client: client) }
        return queue != nil
    }

    private func updateResults(_ history: [String: HistoryEntry], client: ComfyClient) {
        let results = PromptTransform.resultsFromHistory(history, server: client.server.absoluteString)
            .filter { !removedResultIds.contains($0.id) }
        withAnimation(Motion.snappy) {
            self.results = results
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
        case "status", "execution_start", "execution_success", "execution_error", "execution_interrupted":
            queueRevision += 1
        default:
            break
        }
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
            if let client { Task { await handleCompletion(promptId: finishedId, client: client) } }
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

    /// Loads the newest finished image into `latestImage` (the hero's retry after a failure).
    func reloadNewestImage() async { await showNewestResult() }

    /// Replaces the live preview with the finished image of the newest result.
    private func showNewestResult() async {
        guard let client, let item = results.first(where: { $0.media == "image" && $0.promptId == progressPromptId })
                ?? results.first(where: { $0.media == "image" }) else { return }
        guard let data = try? await client.fetchAsset(item.asset), let image = UIImage(data: data) else { return }
        guard !Task.isCancelled, self.client === client else { return }
        latestImage = image
    }

    private func handleCompletion(promptId: String?, client: ComfyClient) async {
        guard self.client === client else { return }
        refreshClock = .distantPast
        await refresh()
        guard self.client === client else { return }
        await showNewestResult()
        guard self.client === client else { return }
        if let promptId, submittedPromptIds.remove(promptId) != nil {
            finishedRuns += 1
            await notifyFinished(promptId: promptId)
        }
        // The server can still list the finished run as active when it sends the event.
        if self.client === client, auto, connection == .connected, runState == .done,
           queue.queuePending.isEmpty, queue.queueRunning.allSatisfy({ $0.promptId == promptId }) {
            // Typing pause (brief 4.3): a half typed word never goes out. Wait until 1.0 s
            // after the last Prompt or Avoid change, at most 4.0 s after this finish.
            let finishedAt = Date()
            autoWaitingForTyping = lastPromptEditAt.map { Date().timeIntervalSince($0) < 1.0 } ?? false
            while auto, self.client === client, connection == .connected,
                  let last = lastPromptEditAt, Date().timeIntervalSince(last) < 1.0,
                  Date().timeIntervalSince(finishedAt) < 4.0 {
                try? await Task.sleep(for: .milliseconds(100))
            }
            autoWaitingForTyping = false
            guard self.client === client, auto else { return }
            if canGenerate {
                await generate()
            } else {
                // Nothing can start the next run. Say so by turning Auto off (brief 4.3.3);
                // errorText already names the connection problem when there is one.
                auto = false
                if errorText == nil, connection == .connected {
                    errorText = generateDisabledReason
                }
            }
        }
        // After Auto has queued the next run, so its background time is not cut short.
        if !isRunning { notifier.endBackgroundTime() }
    }

    // MARK: Generate (mirrors generate in src/useStudio.ts)

    func generate() async {
        guard let client, let workflow, connection == .connected, !submitting else { return }
        submitting = true
        defer { submitting = false }
        let count = max(1, runCount)
        // The permission prompt comes with the first Generate, where its purpose is clear.
        if settings.notifyWhenDone { Task { await notifier.requestAuthorization() } }
        runState = .queued
        batchCancelled = false
        // The run is a snapshot of this draft. Later edits change only the next run.
        runningSnapshotPrompt = workflow.prompt
        runningSnapshotWorkflow = workflow.name
        runSnapshotRevision += 1
        for iteration in 0..<count {
            if batchCancelled || Task.isCancelled || self.client !== client { break }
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
                guard !Task.isCancelled, self.client === client else { return }
                // Stop and clear queue arrived while this submit was in flight.
                if batchCancelled {
                    try? await client.deleteQueued(promptId: promptId)
                } else {
                    submittedPromptIds.insert(promptId)
                }
            } catch {
                guard !Task.isCancelled, self.client === client else { return }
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
        if !Task.isCancelled, self.client === client, seedMode == .increment, let prompt = self.workflow?.prompt {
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
    /// A failed fetch is recorded by kind (missing file vs other failure) for the stage
    /// states; a later success clears it. A missing client (offline) records nothing.
    func originalData(for result: ResultItem) async -> Data? {
        if let cached = ResultImageCache.shared.data(for: result.id) { return cached }
        guard let client else { return nil }
        do {
            let data = try await client.fetchAsset(result.asset)
            assetFailures[result.id] = nil
            ResultImageCache.shared.store(data, for: result.id)
            return data
        } catch {
            let status = (error as? ComfyError)?.httpStatus
            assetFailures[result.id] = status == 404
                ? .missing
                : .failed(status.map { "Server error \($0)" } ?? "Timed out")
            return nil
        }
    }

    func assetFailure(for resultId: String) -> AssetFailure? { assetFailures[resultId] }

    /// Clears a recorded failure and bumps the retry token, so tile and page loads run again.
    func clearAssetFailure(for resultId: String) {
        assetFailures[resultId] = nil
        retryTokens[resultId, default: 0] += 1
    }

    func retryToken(for resultId: String) -> Int { retryTokens[resultId] ?? 0 }

    /// Removes a result from local history only. The server file is never touched here;
    /// "File missing" results offer this because the file is already gone on the server.
    func removeFromHistory(_ resultId: String) {
        removedResultIds.insert(resultId)
        assetFailures[resultId] = nil
        ResultImageCache.shared.remove(prefix: resultId)
        withAnimation(Motion.snappy) {
            results.removeAll { $0.id == resultId }
        }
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
        guard !serverURL.isEmpty, !denied else { return }
        guard let socket else {
            await connect()
            return
        }
        socket.reconnectNow()
        guard connection == .connected else { return }
        let revision = queueRevision
        refreshClock = .distantPast
        if await refresh(), queueRevision == revision {
            await settleRunState()
        }
    }

    /// Settles against the refreshed queue after the socket may have missed a completion.
    private func settleRunState(showNewest: Bool = false) async {
        guard !Task.isCancelled, connection == .connected, !submitting else { return }
        let missedFinish = (runState == .running || runState == .queued)
            && queue.queueRunning.isEmpty && queue.queuePending.isEmpty
        if missedFinish {
            runState = .done
            progressValue = 0
            progressMax = 0
            frames = []
        }
        // Runs that finished while the socket was away are no longer this session's to report.
        let live = Set(queue.queueRunning.map(\.promptId) + queue.queuePending.map(\.promptId))
        submittedPromptIds.formIntersection(live)
        // Auto waits for a finished event to queue the next run; if that event was missed,
        // the loop would stop here without a word.
        if auto, !isRunning {
            await generate()
        }
        if missedFinish || showNewest { await showNewestResult() }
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
        guard settings.tagSuggestions, tags.isEmpty, tagAvailability != .loading, let client else { return }
        tagAvailability = .loading
        do {
            guard let csv = try await client.tagCsv() else {
                if self.client === client { tagAvailability = .unavailable }
                return
            }
            let parsed = await Task.detached { TagIndex.parse(csv: csv) }.value
            guard self.client === client else { return }
            tags = parsed
            tagAvailability = parsed.isEmpty ? .failed : .ready
        } catch {
            guard self.client === client else { return }
            tagAvailability = .failed
        }
    }

    // MARK: Control editing

    func setValue(control: Control, value: JSONValue) {
        guard let workflow else { return }
        let prompt = PromptTransform.withInput(workflow.prompt, nodeId: control.nodeId, key: control.key, value: value)
        self.workflow?.prompt = prompt
        controls = PromptTransform.controlsFor(prompt, definitions: definitions)
        draftRevision += 1
        if control.group == .prompt { lastPromptEditAt = Date() }
    }

    /// Whether Generate can start now, and why not, in the words the controls carry.
    var canGenerate: Bool { generateDisabledReason == nil }

    var generateDisabledReason: String? {
        if connection != .connected { return "Connect to a server first." }
        if workflow == nil { return "Choose a workflow first." }
        if client == nil { return "Connect to a server first." }
        return nil
    }

    /// Field names whose draft value differs from the running job's snapshot (brief 4.2).
    /// A random seed is not a change. Memoised on the draft and snapshot revisions.
    var nextRunChanges: [String] {
        let key = "\(runSnapshotRevision)-\(draftRevision)-\(workflowName)-\(seedMode.rawValue)"
        if key == diffCacheKey { return diffCache }
        defer { diffCacheKey = key }
        diffCache = Self.computeNextRunChanges(
            runningPrompt: runningSnapshotPrompt,
            runningWorkflow: runningSnapshotWorkflow,
            draftPrompt: workflow?.prompt,
            draftWorkflow: workflowName,
            seedMode: seedMode
        )
        return diffCache
    }

    static func computeNextRunChanges(
        runningPrompt: Prompt?, runningWorkflow: String,
        draftPrompt: Prompt?, draftWorkflow: String,
        seedMode: PromptTransform.SeedMode
    ) -> [String] {
        guard let runningPrompt, let draftPrompt else { return [] }
        func fields(_ prompt: Prompt) -> [String: [String]] {
            var result: [String: [String]] = [:]
            for control in PromptTransform.controlsFor(prompt, definitions: [:]) {
                let field: String
                switch control.key {
                case "text", "prompt", "positive":
                    field = control.label == "Negative prompt" ? "Avoid" : "Prompt"
                case "negative": field = "Avoid"
                case "ckpt_name", "unet_name", "model_name": field = "Model"
                case "width", "height": field = "Size"
                case "batch_size", "length", "frames": field = "Images"
                case "seed", "noise_seed": field = "Seed"
                case "lora_name": field = "LoRAs"
                default: field = "Settings"
                }
                result[field, default: []].append(control.value.stringValue ?? "\(control.value.numberValue ?? 0)")
            }
            return result
        }
        let running = fields(runningPrompt)
        let draft = fields(draftPrompt)
        var changes: [String] = []
        if runningWorkflow != draftWorkflow, !runningWorkflow.isEmpty, !draftWorkflow.isEmpty { changes.append("Workflow") }
        for field in ["Prompt", "Avoid", "Model", "Size", "Images", "LoRAs", "Settings"] {
            if (running[field] ?? []).sorted() != (draft[field] ?? []).sorted() { changes.append(field) }
        }
        if seedMode != .random, (running["Seed"] ?? []).sorted() != (draft["Seed"] ?? []).sorted() {
            changes.append("Seed")
        }
        return changes
    }

    func control(id: String) -> Control? {
        controls.first { $0.id == id }
    }

    /// The positive prompt recorded in history.
    func promptText(of result: ResultItem) -> String? {
        let text = PromptTransform.promptText(result.prompt)
        return text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : text
    }

    /// Puts an earlier image's prompt back in the composer, ready to run again or change.
    @discardableResult
    func reusePrompt(of result: ResultItem) -> Bool {
        guard let text = promptText(of: result), let workflow,
              let control = ComposerPrompt.main(controls) else { return false }
        let source = PromptTransform.controlsFor(result.prompt, definitions: [:])
        let avoid = source.first { $0.label == "Negative prompt" }?.value.stringValue ?? ""
        var prompt = PromptTransform.withInput(workflow.prompt, nodeId: control.nodeId, key: control.key, value: .string(text))
        if let target = controls.first(where: { $0.label == "Negative prompt" }) {
            prompt = PromptTransform.withInput(prompt, nodeId: target.nodeId, key: target.key, value: .string(avoid))
        }
        self.workflow?.prompt = prompt
        controls = PromptTransform.controlsFor(prompt, definitions: definitions)
        draftRevision += 1
        lastPromptEditAt = Date()
        return true
    }

    func canReuseSettings(of result: ResultItem) -> Bool {
        !submitting && loadedServer == serverURL && !result.prompt.isEmpty
            && results.contains { $0.id == result.id }
    }

    /// Load an exact copy of the completed run as an editable local workflow.
    @discardableResult
    func reuseSettings(of result: ResultItem) -> Bool {
        guard canReuseSettings(of: result) else { return false }
        auto = false
        seedMode = .fixed
        workflowName = result.workflow
        workflow = Workflow(
            id: "history:\(result.id)", name: result.workflow, prompt: result.prompt,
            pinned: [], bypassed: [], updated: Date(), serverFile: nil
        )
        controls = PromptTransform.controlsFor(result.prompt, definitions: definitions)
        draftRevision += 1
        lastPromptEditAt = Date()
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
