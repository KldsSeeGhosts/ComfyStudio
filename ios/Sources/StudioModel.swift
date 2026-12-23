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
    /// Takes marked as favorites on this device, by result id.
    var favoriteIds: Set<String> = FavoriteStore().load() {
        didSet { favoriteStore.save(favoriteIds) }
    }
    @ObservationIgnored var favoriteStore = FavoriteStore()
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
    /// Prompt id owning the active snapshot, and snapshots of runs queued behind it.
    /// A queued run's snapshot promotes only when that job actually starts.
    private(set) var activeSnapshotPromptId: String?
    private(set) var pendingSnapshots: [String: (prompt: Prompt, workflow: String)] = [:]
    /// Bumped by every draft edit (prompt, Avoid, controls, workflow, reuse).
    private(set) var draftRevision = 0
    private var diffCacheKey = ""
    private var diffCache: [String] = []
    /// When the Prompt or Avoid field last changed, for the Auto typing pause.
    private(set) var lastPromptEditAt: Date?
    /// True while Auto waits for typing to pause before queuing the next run.
    var autoWaitingForTyping = false
    /// The loaded workflow exactly as saved on the server. Draft edits never touch it.
    private(set) var savedBaseline: SavedGraphBaseline?
    private var baselineRevision = 0
    /// Unsaved drafts kept aside when leaving a workflow, by server and workflow name.
    /// Switching back loads the destination as saved; a stashed draft returns only
    /// through `restoreStashedDraft()`.
    private struct WorkflowDraftStash {
        var prompt: Prompt
        var bypassed: [String]
    }
    private var stashedDrafts: [String: WorkflowDraftStash] = [:]
    /// The loaded draft exactly as it arrived (seeds masked), for the stash
    /// guard: leaving a workflow whose draft still matches its arrival made
    /// no new edits, so an earlier stash for it must survive untouched.
    private var arrivalDraftSnapshot: (key: String, prompt: Prompt, bypassed: [String])?
    private var editedFieldsCacheKey = ""
    private var editedFieldsCache: [String] = []
    /// Only the newest workflow load may apply its file; older completions never win.
    private var workflowLoadRevision = 0
    /// The workflow a switch is loading, shown on its tab until it lands or is cancelled.
    private(set) var pendingWorkflowName: String?
    private var workflowSwitchTask: Task<Void, Never>?
    /// The switcher's pinned workflows, in their order, kept on this device.
    var quickPins: [String] = UserDefaults.standard.stringArray(forKey: "quickPins") ?? [] {
        didSet { UserDefaults.standard.set(quickPins, forKey: "quickPins") }
    }
    /// The loaded workflow's own Prompt and Avoid, for "Use the workflow's prompt".
    private(set) var workflowDefaultPromptText: String?
    /// Each workflow's own head (from its server copy), by workflow name, this session.
    private(set) var knownWorkflowHeads: [String: String] = [:]
    private(set) var workflowDefaultNegativeText: String?
    /// Focused prompt field key and caret offsets, kept across editor remounts.
    var focusedPromptField: String?
    var promptCaretOffsets: [String: Int] = [:]
    /// Field to refocus once after a workflow load remounts its editor.
    var pendingPromptFocusRestore: String?

    /// Why a result picture could not be loaded: the file is gone, or the fetch failed.
    enum AssetFailure: Equatable, Sendable {
        case missing
        case failed(String)
    }

    private(set) var assetFailures: [String: AssetFailure] = [:]
    /// One in-flight original fetch per result, shared by every concurrent caller
    /// (viewer thumbnail and full image, hero, gallery, save). The token identifies
    /// the current fetch so a finisher never clears a newer fetch's entry.
    private var originalFetches: [String: (token: UUID, task: Task<Data?, Never>)] = [:]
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
    private var checkedNotificationPermission = false
    /// Prompt ids this device submitted, so notifications only cover its own runs.
    private(set) var submittedPromptIds: Set<String> = []
    /// Prompt ids confirmed cancelled or interrupted; excluded from history backfill.
    private var cancelledPromptIds: Set<String> = []
    /// Prompt ids whose terminal outcome this session already handled, by live event or
    /// by missed-event recovery. Whoever marks an id first owns its completion: counts,
    /// haptics, notifications and Auto fire once, and a late duplicate event is ignored.
    /// Kept for the session (cleared only on a server switch) so a duplicate arriving
    /// after recovery settles cannot queue a second Auto run.
    private var terminalHandledPromptIds: Set<String> = []
    /// Cancellable foreground recovery for outstanding submitted runs (see
    /// `runMissedEventRecovery`). Runs only while the socket reads connected.
    private var missedEventTask: Task<Void, Never>?
    /// When each outstanding id was first seen absent from the server queue with no
    /// history entry yet. Drives the long give-up grace for vanished runs.
    private var missedEventAbsentSince: [String: Date] = [:]
    /// Recovery poll cadence and the absence grace after which a run missing from both
    /// queue and history is settled as failed. Internal so tests can shorten them.
    var missedEventPollInterval: TimeInterval = 5
    var missedEventAbsenceGrace: TimeInterval = 60
    /// Failed backfill attempt counts per prompt id so vanished jobs are forgotten.
    private var backfillAttempts: [String: Int] = [:]
    private static let maxBackfillAttempts = 2
    /// Internal (not private) so tests can inject a stub-session client.
    var client: ComfyClient?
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
    /// queued with, so a reconnect must keep it or runs already waiting go silent. A
    /// server that assigns its own session id instead of honoring the socket URL's
    /// clientId is still matched: `adoptServerSessionId` replaces this with the sid the
    /// server reports on its status events, so the next POST queues under the live
    /// session. MainActor-confined like the rest of the model.
    private var clientId = UUID().uuidString.lowercased()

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
            cancelledPromptIds = []
            terminalHandledPromptIds = []
            missedEventAbsentSince = [:]
            backfillAttempts = [:]
            // Drafts stay keyed to their server; the saved baseline belongs to the old one.
            savedBaseline = nil
            arrivalDraftSnapshot = nil
            baselineRevision += 1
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
            async let objectInfoTask = client.objectInfo()
            async let helperTask = client.helperInstalled()
            self.definitions = (try? await objectInfoTask) ?? [:]
            helperInstalled = (try? await helperTask) ?? false
            Task { await loadTags() }
            await loadWorkflows(client: client, keepCurrent: sameServer && workflow != nil)
            loadedServer = serverURL
            let socket = ComfySocket(server: client.server, clientId: clientId)
            self.socket = socket
            let previewGate = PreviewGate()
            socket.onState = { [weak self, weak socket] state in
                NSLog("ComfySocket: model onState %@", state.rawValue)
                Task { @MainActor in
                    guard let self, let socket, self.socket === socket else { return }
                    self.socketStateChanged(state)
                }
            }
            socket.onEvent = { [weak self, weak socket] event in
                if event.type == "execution_success"
                    || event.type == "execution_error"
                    || event.type == "execution_interrupted" {
                    _ = previewGate.next()
                }
                Task { @MainActor in
                    guard let self, let socket, self.socket === socket else { return }
                    self.handle(event)
                }
            }
            socket.onPreview = { [weak self, weak socket] frame in
                let token = previewGate.next()
                let image = ImageDecoding.downsample(frame.imageData, maxPixel: 1024)
                    ?? UIImage(data: frame.imageData)
                guard previewGate.isLatest(token) else { return }
                let marker = PreviewFrame(mime: frame.mime, imageData: Data(), step: frame.step)
                Task { @MainActor in
                    guard let self, let socket, self.socket === socket,
                          previewGate.isLatest(token) else { return }
                    // A frame arriving after recovery settled the run belongs to a
                    // finished execution; it must not replace the final take.
                    guard self.isRunning else { return }
                    self.frames = [marker]
                    if let image {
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
                let tracked = trackedPromptIds()
                async let historyTask = client.history(maxItems: 200)
                async let queueTask = client.queue()
                var (history, queue) = try await (historyTask, queueTask)
                try Task.checkCancellation()
                // A run can finish while these requests are in flight. Retry the snapshot
                // when a live event says it may already be stale.
                guard queueRevision == revision else { continue }
                history = await backfillMissingHistory(
                    tracked: tracked, queue: queue, history: history, client: client
                )
                try Task.checkCancellation()
                guard queueRevision == revision else { continue }
                if self.queue != queue { self.queue = queue }
                updateResults(history, client: client)
                refreshClock = Date()
                connection = .connected
                errorText = nil
                if tagAvailability == .failed { Task { await loadTags() } }
                finishInitialConnection()
                await settleRunState(showNewest: true)
                startMissedEventRecoveryIfNeeded()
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
        missedEventTask?.cancel()
        missedEventTask = nil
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
    /// ported uiToPrompt; conversion issues keep the workflow runnable as a draft but
    /// never claimable as an exact replay.
    /// What a finished workflow load carries over. Only a user-edited subject carries:
    /// when the draft subject still matches the saved workflow's subject, the
    /// destination loads exactly as saved. Avoid never carries across workflows.
    /// Prompt edits made while the file was in flight win over the snapshot taken at
    /// request time, an intentional clear included. The selected take and the gallery
    /// are untouched, and the leaving workflow's draft is stashed for explicit restore.
    struct WorkflowCarryDecision: Equatable {
        /// Draft text whose subject carries to the destination, or nil to load it as saved.
        var subjectDraftText: String?
    }

    static func workflowCarryDecision(
        sourceBaselinePromptText: String?,
        capturedPrompt: String, livePrompt: String, promptEditedDuringFlight: Bool,
        knownTags: Set<String>
    ) -> WorkflowCarryDecision {
        let effective = promptEditedDuringFlight ? livePrompt : capturedPrompt
        if let baseline = sourceBaselinePromptText {
            let effectiveSubject = PromptHead.split(effective, known: knownTags).subject
            let baselineSubject = PromptHead.split(baseline, known: knownTags).subject
            if effectiveSubject == baselineSubject { return WorkflowCarryDecision(subjectDraftText: nil) }
            return WorkflowCarryDecision(subjectDraftText: effective)
        }
        // No baseline to prove the draft untouched (a reused run, say). An empty draft
        // loads the destination as saved; typing during the flight still wins.
        if effective.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !promptEditedDuringFlight {
            return WorkflowCarryDecision(subjectDraftText: nil)
        }
        return WorkflowCarryDecision(subjectDraftText: effective)
    }

    static func draftKey(server: String, workflowName: String) -> String {
        "\(server)|\(workflowName)"
    }

    /// The server drafts and baselines are scoped to: the connected client's server
    /// when there is one, else the configured address.
    var currentServerKey: String { client?.server.absoluteString ?? serverURL }

    /// Remember the loaded draft exactly as it arrived, for the stash guard.
    private func snapshotArrivalDraft() {
        guard let workflow, !workflowName.isEmpty else {
            arrivalDraftSnapshot = nil
            return
        }
        arrivalDraftSnapshot = (
            key: Self.draftKey(server: currentServerKey, workflowName: workflowName),
            prompt: PromptTransform.maskedSeeds(workflow.prompt),
            bypassed: workflow.bypassed)
    }

    /// Keep the leaving workflow's unsaved edits aside, unless the draft
    /// still matches its arrival snapshot or sits back at its saved copy.
    /// Both leave any earlier stash alone, so passing through a workflow
    /// never destroys edits kept from an earlier visit.
    private func stashLeavingDraftIfEdited() {
        guard let leaving = workflow, !workflowName.isEmpty else { return }
        let key = Self.draftKey(server: currentServerKey, workflowName: workflowName)
        let masked = PromptTransform.maskedSeeds(leaving.prompt)
        if let snap = arrivalDraftSnapshot, snap.key == key,
           snap.prompt == masked,
           snap.bypassed.sorted() == leaving.bypassed.sorted() { return }
        if let baseline = savedBaseline, baseline.workflowName == workflowName,
           baseline.serverKey == currentServerKey,
           PromptTransform.maskedSeeds(baseline.prompt) == masked,
           Set(baseline.bypassed) == Set(leaving.bypassed) { return }
        stashedDrafts[key] = WorkflowDraftStash(prompt: leaving.prompt, bypassed: leaving.bypassed)
    }

    /// Whether Auto may queue the next run for the run that just finished. Checked again
    /// after the typing pause, so a manual Generate, Stop or disconnect during the wait wins.
    static func autoEligible(
        auto: Bool, connected: Bool, runState: RunState,
        runningPromptIds: [String], pendingCount: Int, finishedPromptId: String?
    ) -> Bool {
        guard auto, connected, runState == .done, pendingCount == 0 else { return false }
        return runningPromptIds.allSatisfy { $0 == finishedPromptId }
    }

    /// The asset failure to publish for a fetch error, or nil when nothing is wrong with the
    /// file: cancellation from page churn must never read as a timeout.
    static func assetFailure(forError error: Error, isCancelled: Bool) -> AssetFailure? {
        if isCancelled || error is CancellationError { return nil }
        if let urlError = error as? URLError, urlError.code == .cancelled { return nil }
        let status = (error as? ComfyError)?.httpStatus
        return status == 404 ? .missing : .failed(status.map { "Server error \($0)" } ?? "Timed out")
    }

    // MARK: Workflow switching

    /// Switch from the tab row: the tab shows it is loading until the file lands. A second
    /// switch replaces the first; the active tab cancels it.
    func switchWorkflow(to name: String) {
        guard client != nil, name != workflowName || pendingWorkflowName != nil else { return }
        if name == workflowName {
            cancelWorkflowSwitch()
            return
        }
        workflowSwitchTask?.cancel()
        pendingWorkflowName = name
        workflowSwitchTask = Task { [weak self] in
            await self?.loadWorkflow(name: name)
        }
    }

    /// Drop a switch still in flight: its file, when it arrives, is not applied.
    func cancelWorkflowSwitch() {
        guard pendingWorkflowName != nil else { return }
        workflowLoadRevision += 1
        workflowSwitchTask?.cancel()
        workflowSwitchTask = nil
        pendingWorkflowName = nil
    }

    /// The switcher's order: pinned workflows first in their own order, then the rest by name.
    var quickOrder: [String] {
        let pinned = quickPins.filter { workflowList.contains($0) }
        return pinned + workflowList.filter { !pinned.contains($0) }
    }

    func toggleQuickPin(_ name: String) {
        if let at = quickPins.firstIndex(of: name) {
            quickPins.remove(at: at)
        } else {
            quickPins.append(name)
        }
    }

    func moveQuickPin(_ name: String, by delta: Int) {
        guard let at = quickPins.firstIndex(of: name) else { return }
        let to = at + delta
        guard quickPins.indices.contains(to) else { return }
        quickPins.swapAt(at, to)
    }

    // MARK: LoRAs

    /// Whether the loaded workflow's LoRA node is on (not in the bypass list).
    func loraIsOn(_ nodeId: String) -> Bool {
        !(workflow?.bypassed.contains(nodeId) ?? false)
    }

    /// Turn a LoRA on or off for the next run; queued runs keep their own prompt. Nothing
    /// is saved. A LoRA with a known trigger takes it out of the prompt's head when it goes
    /// off and puts it back when it comes on (desktop `toggle_lora`).
    func setLora(nodeId: String, on: Bool) {
        guard workflow != nil, loraIsOn(nodeId) != on else { return }
        var bypassed = workflow?.bypassed ?? []
        if on {
            bypassed.removeAll { $0 == nodeId }
        } else {
            bypassed.append(nodeId)
        }
        workflow?.bypassed = bypassed
        draftRevision += 1
        let file = controls.first { $0.nodeId == nodeId && $0.key == "lora_name" }?.value.stringValue ?? ""
        guard let trigger = PromptHead.loraTrigger(file),
              let control = ComposerPrompt.main(controls),
              let text = control.value.stringValue else { return }
        let shared = controls.contains {
            $0.key == "lora_name" && $0.nodeId != nodeId && loraIsOn($0.nodeId)
                && PromptHead.loraTrigger($0.value.stringValue ?? "") == trigger
        }
        if !on && shared { return }
        let known = PromptHead.knownTags(knownWorkflowHeads.values)
        let next = on
            ? PromptHead.addHeadTag(text, tag: trigger, known: known)
            : PromptHead.removeHeadTag(text, tag: trigger, known: known)
        if next != text { setValue(control: control, value: .string(next)) }
    }

    func loadWorkflow(name: String) async {
        guard let client, !name.isEmpty else { return }
        // Reloading the workflow already loaded must not clobber its draft edits.
        if name == workflowName, workflow != nil, pendingWorkflowName == nil,
           savedBaseline?.serverKey == client.server.absoluteString {
            return
        }
        workflowLoadRevision += 1
        let token = workflowLoadRevision
        defer {
            if workflowLoadRevision == token, pendingWorkflowName == name { pendingWorkflowName = nil }
        }
        let startRevision = draftRevision
        let capturedServer = client.server.absoluteString
        let sourceName = workflowName
        let capturedPrompt = promptText
        let sourceBaselinePromptText: String? = {
            guard let baseline = savedBaseline, baseline.workflowName == sourceName,
                  baseline.serverKey == capturedServer else { return nil }
            return PromptTransform.promptText(baseline.prompt)
        }()
        let capturedFocusedField = focusedPromptField
        guard let value = try? await client.readServerFile("workflows/\(name).json") else {
            if workflowLoadRevision == token, self.client === client {
                errorText = "Couldn't load \(name). Staying on \(sourceName.isEmpty ? "the current workflow" : sourceName)."
            }
            return
        }
        // A newer switch, a reuse, or a new server superseded this request while it flew.
        guard workflowLoadRevision == token, self.client === client else { return }
        var prompt: Prompt?
        var issues: [String] = []
        if let apiPrompt = try? PromptValidator.validate(value) {
            prompt = apiPrompt
        } else if let graph = EditorGraphConverter.isEditorGraph(value) {
            let converted = EditorGraphConverter.convert(graph, definitions: definitions)
            guard !converted.prompt.isEmpty else {
                NSLog("ComfySocket: workflow \(name) unconvertible: \(converted.issues.joined(separator: "; "))")
                errorText = "Couldn't load \(name): \(converted.issues.first ?? "it is not a usable workflow"). Staying on \(sourceName.isEmpty ? "the current workflow" : sourceName)."
                return
            }
            prompt = converted.prompt
            issues = converted.issues
        }
        guard let prompt else {
            errorText = "Couldn't load \(name). Staying on \(sourceName.isEmpty ? "the current workflow" : sourceName)."
            return
        }
        let workflow = Workflow(
            id: "server:\(client.server):\(name)", name: name, prompt: prompt,
            pinned: [], bypassed: [], updated: Date(), serverFile: "workflows/\(name).json"
        )
        let newControls = PromptTransform.controlsFor(prompt, definitions: definitions)
        let newHasNegative = newControls.contains { $0.label == "Negative prompt" }
        let livePrompt = promptText
        let editedDuringFlight = draftRevision != startRevision
        // Keep the leaving workflow's draft, edits made during the flight included.
        // The workflow still in place here is the source draft, untouched by the load.
        if !sourceName.isEmpty, sourceName != name {
            stashLeavingDraftIfEdited()
        }
        self.workflow = workflow
        self.workflowName = name
        savedBaseline = SavedGraphBaseline(
            prompt: prompt, bypassed: [], conversionIssues: issues,
            workflowName: name, serverKey: capturedServer)
        baselineRevision += 1
        controls = newControls
        workflowDefaultPromptText = PromptTransform.promptText(prompt)
        workflowDefaultNegativeText = newControls.first { $0.label == "Negative prompt" }?.value.stringValue ?? ""
        // The head comes from the server copy just read, never from an edited draft.
        let targetHead = PromptHead.templateHead(workflowDefaultPromptText ?? "")
        knownWorkflowHeads[name] = targetHead
        let known = PromptHead.knownTags(knownWorkflowHeads.values)
        let decision = Self.workflowCarryDecision(
            sourceBaselinePromptText: sourceBaselinePromptText,
            capturedPrompt: capturedPrompt, livePrompt: livePrompt,
            promptEditedDuringFlight: livePrompt != capturedPrompt,
            knownTags: known)
        if let carried = decision.subjectDraftText, let control = ComposerPrompt.main(controls) {
            // The edited subject carries over; the head (trigger and quality tags) is the
            // new workflow's own, so each model keeps the tags it was set up with. Avoid,
            // model, size, sampler, bypass and LoRA edits never carry.
            setValue(control: control, value: .string(PromptHead.carry(carried, targetHead: targetHead, known: known)))
        }
        // Refocus the field that has focus, when it still exists in the new workflow.
        let focusField = editedDuringFlight ? focusedPromptField : capturedFocusedField
        if focusField == "prompt" {
            pendingPromptFocusRestore = "prompt"
        } else if focusField == "avoid", newHasNegative {
            pendingPromptFocusRestore = "avoid"
        } else {
            pendingPromptFocusRestore = nil
        }
        snapshotArrivalDraft()
        draftRevision += 1
        if !issues.isEmpty {
            NSLog("ComfySocket: workflow \(name) conversion issues: \(issues.joined(separator: "; "))")
        }
    }

    // MARK: Refresh

    private func dropCancelledPrompt(_ promptId: String) {
        cancelledPromptIds.insert(promptId)
        backfillAttempts.removeValue(forKey: promptId)
        forgetTrackedPrompt(promptId)
    }

    private func forgetTrackedPrompt(_ promptId: String) {
        submittedPromptIds.remove(promptId)
        pendingSnapshots.removeValue(forKey: promptId)
        if activeSnapshotPromptId == promptId { activeSnapshotPromptId = nil }
    }

    private func trackedPromptIds(extra: String? = nil) -> Set<String> {
        var ids = Set(queue.queueRunning.map(\.promptId))
        ids.formUnion(queue.queuePending.map(\.promptId))
        ids.formUnion(submittedPromptIds)
        if let active = activeSnapshotPromptId { ids.insert(active) }
        ids.formUnion(pendingSnapshots.keys)
        if runState == .running || runState == .queued, let current = progressPromptId {
            ids.insert(current)
        }
        if let extra { ids.insert(extra) }
        ids.subtract(cancelledPromptIds)
        return ids
    }

    /// When `/history` and `/queue` fetch in parallel, history can snapshot just before a run
    /// finishes while queue snapshots after. Refetch any prompt that left the queue with no
    /// history entry yet via `/history/{prompt_id}`, falling back to one history fetch retry.
    private func backfillMissingHistory(
        tracked: Set<String>,
        queue: ComfyQueue,
        history: [String: HistoryEntry],
        client: ComfyClient
    ) async -> [String: HistoryEntry] {
        for promptId in tracked where history[promptId] != nil {
            backfillAttempts.removeValue(forKey: promptId)
        }
        let live = Set(queue.queueRunning.map(\.promptId) + queue.queuePending.map(\.promptId))
        let missing = tracked.filter {
            !live.contains($0)
                && history[$0] == nil
                && !cancelledPromptIds.contains($0)
                && (backfillAttempts[$0] ?? 0) < Self.maxBackfillAttempts
        }
        guard !missing.isEmpty else { return history }
        var merged = history
        var fullRetryIds: [String] = []
        for promptId in missing {
            guard !Task.isCancelled, self.client === client else { return merged }
            guard !cancelledPromptIds.contains(promptId) else { continue }
            if !promptId.isEmpty,
               promptId.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-") }) {
                if let entry = try? await client.historyEntry(promptId) {
                    merged[promptId] = entry
                    backfillAttempts.removeValue(forKey: promptId)
                } else if !Task.isCancelled, self.client === client, !cancelledPromptIds.contains(promptId) {
                    let attempts = (backfillAttempts[promptId] ?? 0) + 1
                    backfillAttempts[promptId] = attempts
                    if attempts >= Self.maxBackfillAttempts {
                        forgetTrackedPrompt(promptId)
                    }
                }
            } else {
                fullRetryIds.append(promptId)
            }
        }
        if !fullRetryIds.isEmpty, !Task.isCancelled, self.client === client {
            if let retried = try? await client.history(maxItems: 200) {
                merged.merge(retried) { _, newer in newer }
            }
            if !Task.isCancelled, self.client === client {
                for promptId in fullRetryIds where !cancelledPromptIds.contains(promptId) {
                    if merged[promptId] != nil {
                        backfillAttempts.removeValue(forKey: promptId)
                    } else {
                        let attempts = (backfillAttempts[promptId] ?? 0) + 1
                        backfillAttempts[promptId] = attempts
                        if attempts >= Self.maxBackfillAttempts {
                            forgetTrackedPrompt(promptId)
                        }
                    }
                }
            }
        }
        return merged
    }

    @discardableResult
    func refresh(expectedPromptId: String? = nil) async -> Bool {
        guard let client, connection == .connected else { return false }
        let now = Date()
        guard now.timeIntervalSince(refreshClock) > 1 else { return false }
        refreshClock = now
        let tracked = trackedPromptIds(extra: expectedPromptId)
        async let queueTask: ComfyQueue? = try? client.queue()
        async let historyTask: [String: HistoryEntry]? = try? client.history(maxItems: 200)
        var (queue, history) = await (queueTask, historyTask)
        guard !Task.isCancelled, self.client === client, connection == .connected,
              refreshClock == now else { return false }
        if let queue, let currentHistory = history {
            history = await backfillMissingHistory(
                tracked: tracked, queue: queue, history: currentHistory, client: client
            )
            guard !Task.isCancelled, self.client === client, connection == .connected,
                  refreshClock == now else { return false }
        }
        if let queue, self.queue != queue { self.queue = queue }
        if let history { updateResults(history, client: client) }
        return queue != nil
    }

    private func updateResults(_ history: [String: HistoryEntry], client: ComfyClient) {
        let results = PromptTransform.resultsFromHistory(history, server: client.server.absoluteString)
            .filter { $0.byStudio && !removedResultIds.contains($0.id) }
        guard self.results != results else { return }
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

    /// Internal (not private) so tests can deliver an early execution_start.
    func handle(_ event: ComfyEvent) {
        switch event.type {
        case "status", "execution_start", "execution_success", "execution_error", "execution_interrupted":
            queueRevision += 1
        default:
            break
        }
        switch event.type {
        case "execution_start":
            // A late start for a run recovery already settled must not resurrect it.
            if let id = event.data["prompt_id"]?.stringValue, terminalHandledPromptIds.contains(id) { return }
            runState = .running
            progressValue = 0
            progressMax = 0
            progressNodeTitle = nil
            frames = []
            if let id = event.data["prompt_id"]?.stringValue {
                progressPromptId = id
                promoteSnapshot(promptId: id)
            }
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
            if let id = event.data["prompt_id"]?.stringValue, terminalHandledPromptIds.contains(id) { return }
            runState = .running
            progressValue = event.data["value"]?.numberValue ?? 0
            progressMax = event.data["max"]?.numberValue ?? 0
        case "preview":
            break // Frames arrive via onPreview.
        case "execution_success":
            let finishedId = event.data["prompt_id"]?.stringValue ?? progressPromptId
            // Recovery may have settled this finish already (or a duplicate may
            // arrive): the first terminal handling owns counts and Auto.
            if let finishedId, !markTerminalHandled(finishedId) { return }
            runState = .done
            if finishedId == activeSnapshotPromptId { activeSnapshotPromptId = nil }
            if let finishedId { pendingSnapshots.removeValue(forKey: finishedId) }
            if let client { Task { await handleCompletion(promptId: finishedId, client: client) } }
        case "execution_error":
            if let id = event.data["prompt_id"]?.stringValue, !markTerminalHandled(id) { return }
            runState = .failed
            // Auto would otherwise stay lit with nothing left to queue it.
            auto = false
            if let id = event.data["prompt_id"]?.stringValue {
                if id == activeSnapshotPromptId { activeSnapshotPromptId = nil }
                pendingSnapshots.removeValue(forKey: id)
            }
            if let id = event.data["prompt_id"]?.stringValue, submittedPromptIds.remove(id) != nil {
                failedRuns += 1
            }
            let nodeType = event.data["node_type"]?.stringValue ?? "Workflow"
            let message = event.data["exception_message"]?.stringValue ?? "Execution failed."
            errorText = "\(nodeType): \(message)"
            Task { await refresh() }
        case "execution_interrupted":
            if let id = event.data["prompt_id"]?.stringValue ?? progressPromptId,
               !markTerminalHandled(id) { return }
            runState = .stopped
            if let id = event.data["prompt_id"]?.stringValue ?? progressPromptId {
                dropCancelledPrompt(id)
            }
            Task { await refresh() }
        case "status", "executed":
            adoptServerSessionId(event)
            Task { await refresh() }
        default:
            break
        }
    }

    /// Loads the newest finished image into `latestImage` (the hero's retry after a failure).
    func reloadNewestImage() async { await showNewestResult() }

    /// Replaces the live preview with the finished image of the newest result, through the
    /// shared asset path: hero, gallery and viewer agree on cached success vs 404/500
    /// failure, and a cancelled fetch publishes nothing.
    private func showNewestResult() async {
        guard let client, let item = results.first(where: { $0.media == "image" && $0.promptId == progressPromptId })
                ?? results.first(where: { $0.media == "image" }) else { return }
        let itemId = item.id
        guard let image = await thumbnail(for: item, maxPixel: 2048) else { return }
        guard !Task.isCancelled, self.client === client,
              results.contains(where: { $0.id == itemId }) else { return }
        latestImage = image
    }

    private func handleCompletion(promptId: String?, client: ComfyClient) async {
        guard self.client === client else { return }
        refreshClock = .distantPast
        await refresh(expectedPromptId: promptId)
        guard self.client === client else { return }
        await showNewestResult()
        guard self.client === client else { return }
        if let promptId, submittedPromptIds.remove(promptId) != nil {
            finishedRuns += 1
            await notifyFinished(promptId: promptId)
        }
        // The server can still list the finished run as active when it sends the event.
        func eligible() -> Bool {
            Self.autoEligible(
                auto: auto, connected: connection == .connected, runState: runState,
                runningPromptIds: queue.queueRunning.map(\.promptId),
                pendingCount: queue.queuePending.count, finishedPromptId: promptId
            )
        }
        if self.client === client, eligible() {
            // Typing pause (brief 4.3): a half typed word never goes out. Wait until 1.0 s
            // after the last Prompt or Avoid change, at most 4.0 s after this finish.
            let finishedAt = Date()
            var cancelled = false
            while auto, self.client === client, connection == .connected,
                  let last = lastPromptEditAt, Date().timeIntervalSince(last) < 1.0,
                  Date().timeIntervalSince(finishedAt) < 4.0 {
                autoWaitingForTyping = true
                do {
                    try await Task.sleep(for: .milliseconds(100))
                } catch {
                    cancelled = true
                    break
                }
            }
            autoWaitingForTyping = false
            if cancelled || Task.isCancelled {
                if !isRunning { notifier.endBackgroundTime() }
                return
            }
            // Ownership can change while waiting: a manual Generate queues a different run,
            // Stop turns Auto off, a disconnect drops the client. Refresh, then recheck.
            refreshClock = .distantPast
            await refresh()
            guard self.client === client, eligible() else {
                if !isRunning { notifier.endBackgroundTime() }
                return
            }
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

    /// Makes a queued run's submit snapshot the active one. Called when its job starts.
    private func promoteSnapshot(promptId: String) {
        guard let snapshot = pendingSnapshots.removeValue(forKey: promptId) else { return }
        runningSnapshotPrompt = snapshot.prompt
        runningSnapshotWorkflow = snapshot.workflow
        activeSnapshotPromptId = promptId
        runSnapshotRevision += 1
    }

    // MARK: Generate (mirrors generate in src/useStudio.ts)

    enum RunKind: Sendable { case draft, saved }

    /// Normal Generate: the saved graph plus the draft's explicit edits, this run's
    /// seed handling, bypassed nodes rewired out, and the output setting applied.
    func generate() async { await submitRuns(.draft) }

    /// Run as saved: exactly one unchanged saved API graph. Every fixed seed, output
    /// node, sampler pass, LoRA and dimension goes out as read from the server, with
    /// no seed, bypass or output rewrites. The draft and preferences are untouched.
    /// Unavailable without an exact baseline; see `runAsSavedDisabledReason`.
    func runAsSaved() async { await submitRuns(.saved) }

    private func submitRuns(_ kind: RunKind) async {
        guard let client, let workflow, connection == .connected, !submitting else { return }
        // A switch still landing must not be answered with the old workflow.
        guard pendingWorkflowName == nil else { return }
        let workflowNameAtSubmit = workflow.name
        let prepared: [Prompt]
        let count: Int
        do {
            switch kind {
            case .draft:
                if seedMode == .increment, PromptTransform.hasSeedPrecisionRisk(workflow.prompt) {
                    throw ComfyError.workflow("A seed in this workflow is too large to increment exactly. Use Random or Fixed seeds for this run.")
                }
                count = max(1, runCount)
                prepared = try (0..<count).map { iteration in
                    let draft = try PromptTransform.prepareDraftRun(
                        workflow.prompt, bypassed: workflow.bypassed, seedMode: seedMode,
                        iteration: iteration, outputMode: .preview,
                        workflowName: workflow.name, definitions: definitions)
                    return try PromptTransform.temporaryPrompt(draft, definitions: definitions)
                }
            case .saved:
                count = 1
                if let reason = savedGraphUnavailableReason {
                    throw ComfyError.workflow(reason)
                }
                prepared = [try PromptTransform.temporaryPrompt(savedBaseline!.prompt, definitions: definitions)]
            }
        } catch {
            // Nothing was claimed or submitted: no queued flag to unwind, and Auto
            // must not retry a batch that can never prepare.
            guard self.client === client, !Task.isCancelled else { return }
            runState = .failed
            auto = false
            errorText = (error as? ComfyError)?.errorDescription ?? error.localizedDescription
            NSLog("ComfySocket: run preparation failed: %@", errorText ?? "")
            return
        }
        // Exact replay is one-shot: Auto must not follow it with a generic
        // draft run when the saved graph finishes.
        if kind == .saved {
            auto = false
            autoWaitingForTyping = false
        }
        submitting = true
        defer { submitting = false }
        batchCancelled = false
        // Snapshot slots: an idle Generate claims the active slot now. A Generate queued
        // behind a running job only registers its snapshot, promoted when that job starts,
        // so the run row keeps describing the run actually executing and the active
        // run state is preserved until then.
        let slotFree = activeSnapshotPromptId == nil && !isRunning
        if slotFree { runState = .queued }
        for iteration in 0..<count {
            if batchCancelled || Task.isCancelled || self.client !== client { break }
            let prompt = prepared[iteration]
            // ComfyUI only accepts canonical lowercase UUIDs; Swift's uuidString is uppercase.
            let promptId = UUID().uuidString.lowercased()
            // The recorded snapshot is the effective graph actually submitted, actual
            // seeds included. Later edits change only the next run.
            let snapshot = (prompt: prompt, workflow: workflowNameAtSubmit)
            let claimsActive = slotFree && iteration == 0
            if claimsActive {
                runningSnapshotPrompt = snapshot.prompt
                runningSnapshotWorkflow = snapshot.workflow
                activeSnapshotPromptId = promptId
                runSnapshotRevision += 1
            } else {
                // Register before the awaited submit: an execution_start racing
                // ahead of the HTTP response must find this snapshot to promote.
                pendingSnapshots[promptId] = snapshot
            }
            let extra: [String: JSONValue] = [
                "studio_workflow": .string(workflow.name),
                "create_time": .number(Date().timeIntervalSince1970 * 1000),
                "preview_method": .string(settings.livePreview ? settings.previewMethod.rawValue : PreviewMethod.none.rawValue),
            ]
            // Drops this run's snapshot when its submit fails or is cancelled.
            // A snapshot an early execution_start already promoted into the active
            // slot stays: it describes the job now executing until that job ends.
            func discardSnapshot() {
                if claimsActive, activeSnapshotPromptId == promptId {
                    activeSnapshotPromptId = nil
                }
                pendingSnapshots.removeValue(forKey: promptId)
            }
            do {
                _ = try await client.submit(SubmittedPrompt(
                    prompt: prompt, clientId: clientId,
                    promptId: promptId, extraData: extra
                ))
                guard !Task.isCancelled, self.client === client else {
                    discardSnapshot()
                    return
                }
                // Stop and clear queue arrived while this submit was in flight.
                if batchCancelled {
                    discardSnapshot()
                    if (try? await client.deleteQueued(promptId: promptId)) != nil, self.client === client {
                        dropCancelledPrompt(promptId)
                    }
                } else if !terminalHandledPromptIds.contains(promptId) {
                    // A fast finish can settle this run before the POST returns; then
                    // nothing is outstanding and recovery must not count it again.
                    submittedPromptIds.insert(promptId)
                    startMissedEventRecoveryIfNeeded()
                }
            } catch {
                discardSnapshot()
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
        // +1 each run: the next batch continues after the last seed used. A saved run
        // never advances the draft, and an imprecise seed is never advanced lossily.
        if kind == .draft, !Task.isCancelled, self.client === client, seedMode == .increment,
           let prompt = self.workflow?.prompt, !PromptTransform.hasSeedPrecisionRisk(prompt) {
            self.workflow?.prompt = PromptTransform.runPrompt(prompt, seedMode: .increment, iteration: count)
            controls = PromptTransform.controlsFor(self.workflow?.prompt ?? prompt, definitions: definitions)
        }
    }

    /// The shared queue also contains jobs submitted outside Studio.
    private func isStudioRun(_ id: String) -> Bool {
        submittedPromptIds.contains(id) || pendingSnapshots[id] != nil || activeSnapshotPromptId == id
            || (queue.queueRunning + queue.queuePending).contains {
                $0.promptId == id && $0.extra["studio_workflow"]?.stringValue != nil
            }
    }

    /// Stops the current run. Auto goes off too: Stop means stop, not skip to the next one.
    func stop() async {
        guard let client else { return }
        auto = false
        if runState == .running, let id = progressPromptId, isStudioRun(id) {
            if (try? await client.interrupt(promptId: id)) != nil, self.client === client {
                dropCancelledPrompt(id)
            }
        } else if let id = queue.queuePending.first(where: { isStudioRun($0.promptId) })?.promptId {
            if (try? await client.deleteQueued(promptId: id)) != nil, self.client === client {
                dropCancelledPrompt(id)
            }
        }
    }

    /// Cancels one queue entry: interrupts it when running, removes it when waiting.
    func cancel(promptId: String) async {
        guard let client, isStudioRun(promptId) else { return }
        if queue.queueRunning.contains(where: { $0.promptId == promptId }) {
            if (try? await client.interrupt(promptId: promptId)) != nil, self.client === client {
                dropCancelledPrompt(promptId)
            }
        } else {
            if (try? await client.deleteQueued(promptId: promptId)) != nil, self.client === client {
                dropCancelledPrompt(promptId)
            }
        }
        refreshClock = .distantPast
        await refresh()
    }

    /// Stop Studio runs only, leaving other clients' jobs alone.
    func stopAll() async {
        guard let client else { return }
        batchCancelled = true
        auto = false
        for run in queue.queuePending where isStudioRun(run.promptId) {
            guard self.client === client else { return }
            if (try? await client.deleteQueued(promptId: run.promptId)) != nil, self.client === client {
                dropCancelledPrompt(run.promptId)
            }
        }
        if self.client === client, let id = queue.queueRunning.first?.promptId ?? progressPromptId, isStudioRun(id) {
            if (try? await client.interrupt(promptId: id)) != nil, self.client === client {
                dropCancelledPrompt(id)
            }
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
    /// Concurrent callers for the same result share one fetch, so the viewer's
    /// thumbnail and full-image tasks starting together send one request, not two.
    /// A waiter cancelled by page churn gets nil and publishes nothing; the shared
    /// fetch still fills the cache for the others. Real HTTP failures publish once
    /// by kind (missing file vs other failure) for the stage states; a later
    /// success clears them. A missing client (offline) records nothing.
    func originalData(for result: ResultItem) async -> Data? {
        if let cached = ResultImageCache.shared.data(for: result.id) { return cached }
        if let shared = originalFetches[result.id] {
            let data = await shared.task.value
            return Task.isCancelled ? nil : data
        }
        guard let client else { return nil }
        let resultId = result.id
        let asset = result.asset
        let token = UUID()
        let task = Task<Data?, Never> { [weak self] in
            guard let self else { return nil }
            do {
                let data = try await client.fetchAsset(asset)
                ResultImageCache.shared.store(data, for: resultId)
                if self.client === client, self.assetFailures[resultId] != nil {
                    self.assetFailures[resultId] = nil
                }
                return data
            } catch {
                // The shared fetch itself is never cancelled by a waiter leaving, so
                // a real failure here is a missing file or a server error, worth
                // publishing. Cancellation-shaped errors still publish nothing.
                if let failure = Self.assetFailure(forError: error, isCancelled: false),
                   self.client === client {
                    self.assetFailures[resultId] = failure
                }
                return nil
            }
        }
        originalFetches[resultId] = (token, task)
        let data = await task.value
        if originalFetches[resultId]?.token == token { originalFetches[resultId] = nil }
        return Task.isCancelled ? nil : data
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
        if assetFailures[resultId] != nil { assetFailures[resultId] = nil }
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
            startMissedEventRecoveryIfNeeded()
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
        pendingSnapshots = pendingSnapshots.filter { live.contains($0.key) }
        if let active = activeSnapshotPromptId, !live.contains(active) { activeSnapshotPromptId = nil }
        // Auto waits for a finished event to queue the next run; if that event was missed,
        // the loop would stop here without a word.
        if auto, !isRunning {
            await generate()
        }
        if missedFinish || showNewest { await showNewestResult() }
    }

    // MARK: Missed-event recovery
    //
    // The socket can read connected while its listener is gone (a replacement
    // registration dropped server-side, a stalled receive loop), and then no
    // execution event ever arrives: the run sits Queued with Stop showing long
    // after the server finished it. While any run this device submitted is
    // still outstanding, a low-overhead loop proves each one's terminal state
    // with single history entries and settles it through the same completion
    // paths the live events use. It never settles on an empty queue or a
    // missing history entry alone.

    /// Terminal outcome proven by one server history entry.
    enum TerminalOutcome: Equatable, Sendable {
        case success
        case error(String)
        case interrupted
    }

    /// The proven terminal outcome of a history entry, or nil while the entry
    /// is missing or unfinished. Explicit interrupt and error evidence resolves
    /// before the completed flag: an interrupted run can carry `status_str`
    /// "error" with `completed` false, and an error message wins over any
    /// success-shaped fields, so a failed run can never read as a success.
    /// Interruption is checked ahead of the plain error status. Success alone
    /// requires proof of completion (`completed` true).
    static func terminalOutcome(of entry: HistoryEntry?) -> TerminalOutcome? {
        guard let status = entry?.status else { return nil }
        let messages = (status.messages ?? []).compactMap(\.arrayValue)
        func payload(of message: [JSONValue]) -> [String: JSONValue] {
            message.last?.objectValue ?? [:]
        }
        if messages.contains(where: { $0.first?.stringValue == "execution_interrupted" }) {
            return .interrupted
        }
        if let errorMessage = messages.last(where: { $0.first?.stringValue == "execution_error" }) {
            let data = payload(of: errorMessage)
            let nodeType = data["node_type"]?.stringValue ?? "Workflow"
            let text = data["exception_message"]?.stringValue ?? "Execution failed."
            return .error("\(nodeType): \(text)")
        }
        if status.statusStr == "error" { return .error("Execution failed.") }
        guard status.completed == true else { return nil }
        return .success
    }

    /// True the first time an id's terminal outcome is handled, false for every
    /// later claim (late or duplicate live event, recovery recheck).
    private func markTerminalHandled(_ promptId: String) -> Bool {
        guard !terminalHandledPromptIds.contains(promptId) else { return false }
        terminalHandledPromptIds.insert(promptId)
        return true
    }

    /// Queues POSTs under the session the server actually assigned. Servers that
    /// honor the socket URL's clientId echo it back as sid, so this is a no-op
    /// there; a server that assigns its own sid would otherwise route every
    /// execution event for our runs to a socket nobody is listening on.
    private func adoptServerSessionId(_ event: ComfyEvent) {
        guard let sid = event.data["sid"]?.stringValue, !sid.isEmpty, sid != clientId else { return }
        NSLog("ComfySocket: server session %@ adopted for queued runs", sid)
        clientId = sid
    }

    /// Submitted runs with no proven terminal state yet: ownership, snapshot
    /// identities and the executing run, minus handled and cancelled ids.
    /// Queue membership is checked fresh each tick, never cached here.
    private func missedEventOutstandingIds() -> Set<String> {
        var ids = submittedPromptIds
        ids.formUnion(pendingSnapshots.keys)
        if let active = activeSnapshotPromptId { ids.insert(active) }
        if runState == .running || runState == .queued, let current = progressPromptId {
            ids.insert(current)
        }
        ids.subtract(terminalHandledPromptIds)
        ids.subtract(cancelledPromptIds)
        return ids
    }

    private func startMissedEventRecoveryIfNeeded() {
        guard missedEventTask == nil, connection == .connected, let client,
              !missedEventOutstandingIds().isEmpty else { return }
        missedEventTask = Task { [weak self] in
            await self?.runMissedEventRecovery(client: client)
        }
    }

    /// Whether this id is the run the visible run state describes, so settling
    /// a queued-behind batch entry never clobbers the run actually executing.
    private func isCurrentRun(_ promptId: String) -> Bool {
        activeSnapshotPromptId == promptId || progressPromptId == promptId
            || (activeSnapshotPromptId == nil && progressPromptId == nil)
    }

    private func runMissedEventRecovery(client: ComfyClient) async {
        var consecutiveQueueFailures = 0
        while !Task.isCancelled {
            let base = max(missedEventPollInterval, 0.05)
            let wait = min(base * Double(1 << min(consecutiveQueueFailures, 2)), base * 4)
            try? await Task.sleep(for: .seconds(wait))
            guard !Task.isCancelled, self.client === client, connection == .connected else { break }
            let outstanding = missedEventOutstandingIds()
            guard !outstanding.isEmpty else { break }
            missedEventAbsentSince = missedEventAbsentSince.filter { outstanding.contains($0.key) }
            let revision = queueRevision
            let queueNow = try? await client.queue()
            guard !Task.isCancelled, self.client === client else { continue }
            if let queueNow {
                consecutiveQueueFailures = 0
                if queueRevision == revision, self.queue != queueNow { self.queue = queueNow }
            } else {
                consecutiveQueueFailures = min(consecutiveQueueFailures + 1, 2)
            }
            let runningIds = Set(queueNow?.queueRunning.map(\.promptId) ?? [])
            let pendingIds = Set(queueNow?.queuePending.map(\.promptId) ?? [])
            for promptId in outstanding.sorted() {
                guard !Task.isCancelled, self.client === client,
                      !terminalHandledPromptIds.contains(promptId),
                      !cancelledPromptIds.contains(promptId) else { continue }
                if queueNow != nil {
                    if runningIds.contains(promptId) {
                        // Still executing on the server: a stale or missing
                        // history entry proves nothing yet. When the socket
                        // missed execution_start, this fresh queue proof shows
                        // the owned current run as running instead of queued.
                        // Progress and preview frames stay as received; no
                        // steps are invented and no terminal state is touched.
                        missedEventAbsentSince.removeValue(forKey: promptId)
                        if runState == .queued && isCurrentRun(promptId) {
                            runState = .running
                            progressPromptId = promptId
                        }
                        continue
                    }
                    if pendingIds.contains(promptId) {
                        missedEventAbsentSince.removeValue(forKey: promptId)
                        continue
                    }
                } else {
                    // A failed queue read proves neither running nor absence
                    // and breaks any continuous-absence count. A history
                    // entry below may still prove a terminal outcome, but
                    // absence may never be counted from this tick alone.
                    missedEventAbsentSince.removeValue(forKey: promptId)
                }
                let entry: HistoryEntry?
                do {
                    entry = try await client.historyEntry(promptId)
                } catch {
                    // A failed history read is unknown, not confirmed
                    // absence: it counts toward nothing and breaks continuity.
                    missedEventAbsentSince.removeValue(forKey: promptId)
                    continue
                }
                guard !Task.isCancelled, self.client === client else { continue }
                switch Self.terminalOutcome(of: entry) {
                case .success:
                    missedEventAbsentSince.removeValue(forKey: promptId)
                    settleRecoveredSuccess(promptId, client: client)
                case .error(let message):
                    missedEventAbsentSince.removeValue(forKey: promptId)
                    settleRecoveredFailure(promptId, message: message)
                case .interrupted:
                    missedEventAbsentSince.removeValue(forKey: promptId)
                    settleRecoveredInterrupted(promptId)
                case nil:
                    // Only continuous confirmed absence counts toward the
                    // give-up grace: a successful queue read with the id in
                    // neither list, plus a successful history read returning
                    // no entry. An unfinished existing entry, a failed read,
                    // or a failed queue read breaks continuity instead. A
                    // vanished run (for example after a server restart
                    // cleared its in-memory history) is the only settle here.
                    if entry != nil || queueNow == nil {
                        missedEventAbsentSince.removeValue(forKey: promptId)
                        continue
                    }
                    if let since = missedEventAbsentSince[promptId] {
                        if Date().timeIntervalSince(since) >= missedEventAbsenceGrace {
                            missedEventAbsentSince.removeValue(forKey: promptId)
                            settleRecoveredFailure(
                                promptId, message: "The run left the server queue without finishing.")
                        }
                    } else {
                        missedEventAbsentSince[promptId] = Date()
                    }
                }
            }
        }
        missedEventTask = nil
    }

    /// Settles a recovery-proven success through the live completion path:
    /// result refresh, final take on screen, ownership count and Auto, once.
    private func settleRecoveredSuccess(_ promptId: String, client: ComfyClient) {
        guard markTerminalHandled(promptId) else { return }
        let current = isCurrentRun(promptId)
        if activeSnapshotPromptId == promptId { activeSnapshotPromptId = nil }
        pendingSnapshots.removeValue(forKey: promptId)
        if current {
            runState = .done
            progressValue = 0
            progressMax = 0
            progressNodeTitle = nil
            frames = []
        }
        Task { await handleCompletion(promptId: promptId, client: client) }
    }

    /// Settles a recovery-proven error (or a vanished run): failed state mirroring
    /// the live execution_error path, counted once for runs this device owns.
    private func settleRecoveredFailure(_ promptId: String, message: String) {
        guard markTerminalHandled(promptId) else { return }
        let current = isCurrentRun(promptId)
        if activeSnapshotPromptId == promptId { activeSnapshotPromptId = nil }
        pendingSnapshots.removeValue(forKey: promptId)
        if submittedPromptIds.remove(promptId) != nil { failedRuns += 1 }
        if current {
            runState = .failed
            auto = false
            errorText = message
            progressValue = 0
            progressMax = 0
            progressNodeTitle = nil
            frames = []
        }
        Task { await refresh() }
    }

    /// Settles a recovery-proven interruption, mirroring the live event path.
    private func settleRecoveredInterrupted(_ promptId: String) {
        guard markTerminalHandled(promptId) else { return }
        let current = isCurrentRun(promptId)
        dropCancelledPrompt(promptId)
        if current {
            runState = .stopped
            progressValue = 0
            progressMax = 0
            progressNodeTitle = nil
            frames = []
        }
        Task { await refresh() }
    }

    private func notifyFinished(promptId: String) async {
        guard settings.notifyWhenDone else { return }
        if UIApplication.shared.applicationState == .active {
            // Ask after the first completed run from this phone, without holding up Auto.
            if !checkedNotificationPermission {
                checkedNotificationPermission = true
                Task { await notifier.requestAuthorization() }
            }
            return
        }
        // Count what the run actually produced: a batch makes several images, and a run can
        // also end with no image at all (a video, a text output, or nothing saved).
        let outputs = results.filter { $0.promptId == promptId }
        let images = outputs.filter { $0.media == "image" }
        var image: UIImage?
        if let first = images.first, first.asset.type != "temp" {
            image = await self.thumbnail(for: first, maxPixel: 480)
        }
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
            guard !Task.isCancelled, self.client === client else { return }
            tagAvailability = .failed
        }
    }

    // MARK: Control editing

    func setValue(control: Control, value: JSONValue) {
        guard let workflow else { return }
        // Changing only the model changes only the model. Size, steps, sampler,
        // scheduler and CFG stay as they are; recommendations are opt-in below.
        let prompt = PromptTransform.withInput(workflow.prompt, nodeId: control.nodeId, key: control.key, value: value)
        self.workflow?.prompt = prompt
        if let index = controls.firstIndex(where: { $0.id == control.id }),
           controls[index].value.jsType == value.jsType {
            controls[index].value = value
        } else {
            controls = PromptTransform.controlsFor(prompt, definitions: definitions)
        }
        draftRevision += 1
        if control.group == .prompt { lastPromptEditAt = Date() }
    }

    /// The recommended sampling for the model file the draft currently selects,
    /// when that file is a known distilled model. Reading it changes nothing.
    var recommendedSamplingProfile: PromptTransform.SamplingProfile? {
        for control in controls where ["ckpt_name", "unet_name", "model_name"].contains(control.key) {
            if let name = control.value.stringValue,
               let profile = PromptTransform.samplingProfile(forModelFile: name) {
                return profile
            }
        }
        return nil
    }

    /// Applies the recommended sampling to the sampler nodes fed by the draft's
    /// model loaders. This is the only path that rewrites sampling values, and
    /// only when called. Returns false when no recommendation applies.
    @discardableResult
    func applyRecommendedSampling() -> Bool {
        guard let workflow, let profile = recommendedSamplingProfile else { return false }
        var prompt = workflow.prompt
        let loaderNodeIds = controls
            .filter { ["ckpt_name", "unet_name", "model_name"].contains($0.key) }
            .map(\.nodeId)
        for nodeId in loaderNodeIds.flatMap({ PromptTransform.samplerNodes(forModelNode: $0, in: prompt) }) {
            guard var node = prompt[nodeId] else { continue }
            for (key, value) in profile.values where node.inputs[key] != nil {
                node.inputs[key] = value
            }
            prompt[nodeId] = node
        }
        self.workflow?.prompt = prompt
        controls = PromptTransform.controlsFor(prompt, definitions: definitions)
        draftRevision += 1
        return true
    }

    /// The compact opt-in preset choices the current draft offers right now.
    /// Discovery only reads the draft graph, so nothing applies on its own;
    /// views read this when they show the choices.
    var presetChoices: [PromptTransform.PresetChoice] {
        guard let workflow else { return [] }
        return PromptTransform.presetChoices(prompt: workflow.prompt, bypassed: workflow.bypassed)
    }

    /// Apply one preset choice to the current draft by id. The graph is
    /// revalidated as it stands now: a stale, disabled, ambiguous or
    /// off-pattern path changes nothing and says so. A fit writes only the
    /// field the choice names into the draft graph; the saved baseline
    /// never moves.
    @discardableResult
    func applyPresetChoice(id: String) -> Bool {
        guard let workflow else { return false }
        guard let next = PromptTransform.applyPreset(prompt: workflow.prompt, bypassed: workflow.bypassed, id: id) else {
            errorText = "That choice no longer fits this workflow. Nothing was changed."
            return false
        }
        if next == workflow.prompt { return true }
        self.workflow?.prompt = next
        controls = PromptTransform.controlsFor(next, definitions: definitions)
        draftRevision += 1
        return true
    }

    /// Whether Generate can start now, and why not, in the words the controls carry.
    var canGenerate: Bool { generateDisabledReason == nil }

    var generateDisabledReason: String? {
        if connection != .connected { return "Connect to a server first." }
        if workflow == nil { return "Choose a workflow first." }
        if client == nil { return "Connect to a server first." }
        if let pendingWorkflowName { return "Waiting for \(pendingWorkflowName) to load." }
        return nil
    }

    /// Field names whose draft value differs from the running job's snapshot (brief 4.2).
    /// The snapshot is the effective submitted graph and the draft is prepared the
    /// same way before comparing, so bypass and output rewrites are not changes.
    /// A random seed is not a change. Memoised on the draft and snapshot revisions.
    var nextRunChanges: [String] {
        let key = "\(runSnapshotRevision)-\(draftRevision)-\(workflowName)-\(seedMode.rawValue)-\(settings.outputMode.rawValue)-\((workflow?.bypassed ?? []).joined(separator: ","))"
        if key == diffCacheKey { return diffCache }
        defer { diffCacheKey = key }
        diffCache = Self.computeNextRunChanges(
            runningPrompt: runningSnapshotPrompt,
            runningWorkflow: runningSnapshotWorkflow,
            draftPrompt: workflow?.prompt,
            draftWorkflow: workflowName,
            seedMode: seedMode,
            draftBypassed: workflow?.bypassed ?? [],
            outputMode: settings.outputMode,
            definitions: definitions
        )
        return diffCache
    }

    static func computeNextRunChanges(
        runningPrompt: Prompt?, runningWorkflow: String,
        draftPrompt: Prompt?, draftWorkflow: String,
        seedMode: PromptTransform.SeedMode,
        draftBypassed: [String] = [], outputMode: OutputMode = .workflow,
        definitions: NodeDefinitions = [:]
    ) -> [String] {
        guard let runningPrompt, let draftPrompt else { return [] }
        var effectiveDraft = draftPrompt
        if !draftBypassed.isEmpty {
            effectiveDraft = (try? PromptTransform.bypassNodes(effectiveDraft, ids: draftBypassed, definitions: definitions)) ?? effectiveDraft
        }
        effectiveDraft = PromptTransform.applyOutputMode(
            effectiveDraft, mode: outputMode, workflowName: draftWorkflow)
        func fields(_ prompt: Prompt) -> [String: [String]] {
            var result: [String: [String]] = [:]
            let allControls = PromptTransform.controlsFor(prompt, definitions: [:])
            let hasCheckpoint = allControls.contains { $0.key == "ckpt_name" || $0.key == "unet_name" }
            for control in allControls {
                let field: String
                switch control.key {
                case "text", "prompt", "positive":
                    field = control.label == "Negative prompt" ? "Avoid" : "Prompt"
                case "negative": field = "Avoid"
                case "ckpt_name", "unet_name": field = "Model"
                case "model_name": field = hasCheckpoint ? "Settings" : "Model"
                case "width", "height": field = "Size"
                case "batch_size", "length", "frames": field = "Images"
                case "seed", "noise_seed": field = "Seed"
                case "lora_name", "strength_model", "strength_clip": field = "LoRAs"
                default: field = "Settings"
                }
                // Canonical JSON keeps large seeds exact where a Double reading would blur them.
                result[field, default: []].append((try? CanonicalJSON.serialize(control.value)) ?? control.value.stringValue ?? "0")
            }
            return result
        }
        let running = fields(runningPrompt)
        let draft = fields(effectiveDraft)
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

    // MARK: Saved graph and draft

    /// Whether a server-read baseline exists for the loaded workflow, exact or not.
    var hasSavedBaseline: Bool { savedBaseline != nil }

    /// Why the saved graph cannot be submitted unchanged, ignoring connection and
    /// switch state. Nil only when an exact baseline is in hand.
    var savedGraphUnavailableReason: String? {
        guard let baseline = savedBaseline else {
            return "Run as saved needs a workflow loaded from the server."
        }
        if baseline.workflowName != workflowName || baseline.serverKey != currentServerKey {
            return "Run as saved needs \(baseline.workflowName) as saved on its server."
        }
        if !baseline.conversionIssues.isEmpty {
            return "This workflow did not convert exactly, so Run as saved is not available. Run the draft instead."
        }
        if baseline.prompt.isEmpty {
            return "Run as saved needs a workflow loaded from the server."
        }
        if PromptTransform.hasSeedPrecisionRisk(baseline.prompt) {
            return "A saved seed is too large to replay exactly, so Run as saved is not available."
        }
        return nil
    }

    /// Whether Run as saved can start now, and why not, for the run controls.
    var canRunAsSaved: Bool { runAsSavedDisabledReason == nil }

    var runAsSavedDisabledReason: String? {
        if connection != .connected { return "Connect to a server first." }
        if workflow == nil { return "Choose a workflow first." }
        if client == nil { return "Connect to a server first." }
        if let pendingWorkflowName { return "Waiting for \(pendingWorkflowName) to load." }
        return savedGraphUnavailableReason
    }

    static func computeEditedFields(
        baselinePrompt: Prompt, baselineBypassed: [String],
        draftPrompt: Prompt, draftBypassed: [String]
    ) -> [String] {
        var fields = computeNextRunChanges(
            runningPrompt: baselinePrompt, runningWorkflow: "saved",
            draftPrompt: draftPrompt, draftWorkflow: "saved",
            seedMode: .fixed, draftBypassed: draftBypassed)
        let baselineSet = Set(baselineBypassed)
        let draftSet = Set(draftBypassed)
        if baselineSet != draftSet {
            for nodeId in baselineSet.symmetricDifference(draftSet) {
                let classType = baselinePrompt[nodeId]?.classType ?? draftPrompt[nodeId]?.classType ?? ""
                let field = classType.lowercased().contains("lora") ? "LoRAs" : "Settings"
                if !fields.contains(field) { fields.append(field) }
            }
        }
        return ["Prompt", "Avoid", "Model", "Size", "Images", "LoRAs", "Settings", "Seed"]
            .filter { fields.contains($0) }
    }

    /// Field names whose draft value differs from the saved baseline, bypasses
    /// included. Empty when nothing is edited or no baseline is loaded.
    var editedFieldsVsSaved: [String] {
        guard let baseline = savedBaseline, baseline.workflowName == workflowName,
              baseline.serverKey == currentServerKey, let draft = workflow else { return [] }
        let key = "\(baselineRevision)-\(draftRevision)"
        if key == editedFieldsCacheKey { return editedFieldsCache }
        editedFieldsCacheKey = key
        editedFieldsCache = Self.computeEditedFields(
            baselinePrompt: baseline.prompt, baselineBypassed: baseline.bypassed,
            draftPrompt: draft.prompt, draftBypassed: draft.bypassed)
        return editedFieldsCache
    }

    var hasUnsavedEdits: Bool { !editedFieldsVsSaved.isEmpty }

    /// Restores every draft override, bypasses included, from the latest known
    /// good save, and drops any stashed draft for this workflow. False when
    /// there is no baseline to restore from.
    @discardableResult
    func resetDraftToSaved() -> Bool {
        guard let baseline = savedBaseline, baseline.workflowName == workflowName,
              baseline.serverKey == currentServerKey, var current = workflow else { return false }
        current.prompt = baseline.prompt
        current.bypassed = baseline.bypassed
        workflow = current
        controls = PromptTransform.controlsFor(baseline.prompt, definitions: definitions)
        stashedDrafts.removeValue(
            forKey: Self.draftKey(server: currentServerKey, workflowName: workflowName))
        snapshotArrivalDraft()
        draftRevision += 1
        return true
    }

    /// Whether an earlier visit to this workflow left a draft worth restoring.
    var hasStashedDraft: Bool {
        guard let stash = stashedDrafts[Self.draftKey(server: currentServerKey, workflowName: workflowName)],
              let current = workflow else { return false }
        return PromptTransform.maskedSeeds(stash.prompt) != PromptTransform.maskedSeeds(current.prompt)
            || stash.bypassed.sorted() != current.bypassed.sorted()
    }

    /// Puts the draft kept from an earlier visit to this workflow back in place of
    /// the loaded saved graph. Switching back alone never does this.
    @discardableResult
    func restoreStashedDraft() -> Bool {
        let key = Self.draftKey(server: currentServerKey, workflowName: workflowName)
        guard var current = workflow, let stash = stashedDrafts[key] else { return false }
        current.prompt = stash.prompt
        current.bypassed = stash.bypassed
        workflow = current
        controls = PromptTransform.controlsFor(stash.prompt, definitions: definitions)
        stashedDrafts.removeValue(forKey: key)
        snapshotArrivalDraft()
        draftRevision += 1
        return true
    }

    private static func displayValue(_ value: JSONValue?) -> String? {
        switch value {
        case .string(let text): return text
        case .largeUnsigned(let number): return String(number)
        case .number(let number):
            if let integer = Int64(exactly: number) { return String(integer) }
            return String(number)
        default: return nil
        }
    }

    /// The settings of the graph a normal Generate would submit next, seeds as
    /// they stand in the draft (the seed mode says what happens to them), with
    /// bypassed nodes already rewired out. Nil when preparation would fail.
    static func effectiveSettings(
        from prompt: Prompt, seedMode: PromptTransform.SeedMode
    ) -> EffectiveRunSettings {
        let controls = PromptTransform.controlsFor(prompt, definitions: [:])
        var model: String?
        var size: String?
        var samplers: [String] = []
        var loras: [String] = []
        let sortedNodeIds = prompt.keys.sorted(by: { $0.localizedStandardCompare($1) == .orderedAscending })
        // The checkpoint wins over a generic upscaler model_name wherever
        // its loader sits in the graph.
        for key in ["ckpt_name", "unet_name", "model_name"] where model == nil {
            for nodeId in sortedNodeIds {
                if let value = displayValue(prompt[nodeId]?.inputs[key]) { model = value; break }
            }
        }
        for nodeId in sortedNodeIds {
            guard let node = prompt[nodeId] else { continue }
            if size == nil, let width = displayValue(node.inputs["width"]),
               let height = displayValue(node.inputs["height"]) {
                size = "\(width) × \(height)"
            }
            let lowerClass = node.classType.lowercased()
            if lowerClass.contains("sampler") {
                var parts: [String] = []
                if let sampler = displayValue(node.inputs["sampler_name"]) { parts.append(sampler) }
                if let steps = displayValue(node.inputs["steps"]) { parts.append("\(steps) steps") }
                if let cfg = displayValue(node.inputs["cfg"]) { parts.append("CFG \(cfg)") }
                if let scheduler = displayValue(node.inputs["scheduler"]) { parts.append(scheduler) }
                if let denoise = displayValue(node.inputs["denoise"]) { parts.append("denoise \(denoise)") }
                if let start = displayValue(node.inputs["start_at_step"]),
                   let end = displayValue(node.inputs["end_at_step"]) {
                    parts.append("at steps \(start)-\(end)")
                }
                let name = node.title ?? node.classType
                samplers.append(parts.isEmpty ? "\(name) #\(nodeId)" : "\(name) #\(nodeId): \(parts.joined(separator: ", "))")
            }
            if let lora = node.inputs["lora_name"]?.stringValue {
                if let strength = displayValue(node.inputs["strength_model"]) {
                    loras.append("\(lora) @ \(strength)")
                } else {
                    loras.append(lora)
                }
            }
        }
        return EffectiveRunSettings(
            promptText: PromptTransform.promptText(prompt),
            negativeText: controls.first(where: { $0.label == "Negative prompt" })?.value.stringValue,
            model: model, size: size, samplers: samplers, loras: loras, seedMode: seedMode)
    }

    private var effectivePreparation: (settings: EffectiveRunSettings?, error: String?) {
        guard let workflow else { return (nil, "Choose a workflow first.") }
        do {
            let prepared = try PromptTransform.prepareDraftRun(
                workflow.prompt, bypassed: workflow.bypassed, seedMode: .fixed, iteration: 0,
                outputMode: settings.outputMode, workflowName: workflow.name, definitions: definitions)
            return (Self.effectiveSettings(from: prepared, seedMode: seedMode), nil)
        } catch {
            return (nil, (error as? ComfyError)?.errorDescription ?? error.localizedDescription)
        }
    }

    /// What the next normal Generate would submit, in words. Nil when there is no
    /// workflow or its preparation would fail; `effectiveNextRunError` says why.
    var effectiveNextRunSettings: EffectiveRunSettings? { effectivePreparation.settings }

    var effectiveNextRunError: String? { effectivePreparation.error }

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
    /// History reuse stays separate from saved workflows: it sets no baseline, so
    /// Run as saved and reset stay unavailable until a server workflow loads.
    @discardableResult
    func reuseSettings(of result: ResultItem) -> Bool {
        guard canReuseSettings(of: result) else { return false }
        workflowLoadRevision += 1
        pendingPromptFocusRestore = nil
        auto = false
        seedMode = .fixed
        if workflow != nil, !workflowName.isEmpty, workflowName != result.workflow {
            stashLeavingDraftIfEdited()
        }
        savedBaseline = nil
        baselineRevision += 1
        workflowName = result.workflow
        workflow = Workflow(
            id: "history:\(result.id)", name: result.workflow, prompt: result.prompt,
            pinned: [], bypassed: [], updated: Date(), serverFile: nil
        )
        controls = PromptTransform.controlsFor(result.prompt, definitions: definitions)
        workflowDefaultPromptText = PromptTransform.promptText(result.prompt)
        workflowDefaultNegativeText = controls.first { $0.label == "Negative prompt" }?.value.stringValue ?? ""
        snapshotArrivalDraft()
        draftRevision += 1
        lastPromptEditAt = Date()
        return true
    }

    /// The draft differs from the loaded workflow's own Prompt or Avoid.
    var workflowPromptDiffersFromDefault: Bool {
        guard let defaultPrompt = workflowDefaultPromptText else { return false }
        if promptText != defaultPrompt { return true }
        return negativeText != (workflowDefaultNegativeText ?? "")
    }

    /// Explicitly puts the selected workflow's own Prompt and Avoid back in the draft.
    /// Prompt and Avoid only; `resetDraftToSaved()` restores every override.
    func restoreWorkflowDefaultPrompt() {
        guard let defaultPrompt = workflowDefaultPromptText,
              let control = ComposerPrompt.main(controls) else { return }
        setValue(control: control, value: .string(defaultPrompt))
        if let negative = controls.first(where: { $0.label == "Negative prompt" }) {
            setValue(control: negative, value: .string(workflowDefaultNegativeText ?? ""))
        }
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

/// Thread-safe sequence counter so bursty WebSocket preview frames coalesce
/// and a stale decode cannot overwrite a newer preview or finished run.
private final class PreviewGate: @unchecked Sendable {
    private let lock = NSLock()
    private var seq: UInt64 = 0

    func next() -> UInt64 {
        lock.lock()
        defer { lock.unlock() }
        seq &+= 1
        return seq
    }

    func isLatest(_ token: UInt64) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return seq == token
    }
}
