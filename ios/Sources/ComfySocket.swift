import Foundation

// MARK: - WebSocket events (mirrors subscribe + preview decoding in src/client.ts and lib.rs)

struct ComfyEvent: Sendable {
    var type: String
    var data: [String: JSONValue]
}

/// Live preview state decoded from the socket's binary frames.
struct PreviewFrame: Equatable, Sendable {
    var mime: String
    var imageData: Data
    var step: Int
}

/// Owns the WebSocket connection: text events, binary preview frames, reconnect with backoff.
final class ComfySocket: NSObject, URLSessionWebSocketDelegate, @unchecked Sendable {
    /// `connected`, `reconnecting`, `denied` — mirrors the desktop's connection states.
    enum ConnectionState: String, Sendable {
        case connected, reconnecting, denied
    }

    let server: URL
    let clientId: String
    /// The live task. Nil while a reconnect is waiting, so late callbacks from the task that
    /// failed are ignored instead of starting a second reconnect or a second receive loop.
    private var task: URLSessionWebSocketTask?
    private var delay: TimeInterval = 1
    /// Bumped by every reconnect, so a timer from an earlier one does nothing when it fires.
    private var generation = 0
    private let lock = NSLock()
    private var stopped = false
    private(set) var state: ConnectionState = .reconnecting
    /// The foreground ping still waiting for its pong.
    private var pingToken: UUID?
    /// Periodic keepalive timer while connected, mirroring desktop's 15 s ping / 45 s silence limit.
    private var heartbeatTimer: DispatchSourceTimer?
    private var lastHeard = Date()
    private static let pingInterval: TimeInterval = 15
    private static let silenceLimit: TimeInterval = 45
    private let queue = DispatchQueue(label: "com.kidsseeghosts.comfy-studio.socket", qos: .userInitiated)

    var onEvent: ((ComfyEvent) -> Void)?
    var onPreview: ((PreviewFrame) -> Void)?
    var onState: ((ConnectionState) -> Void)?

    init(server: URL, clientId: String) {
        self.server = server
        self.clientId = clientId
        let builtURL: URL = {
            guard var components = URLComponents(url: server, resolvingAgainstBaseURL: false) else {
                return server.appendingPathComponent("ws")
            }
            components.scheme = components.scheme == "https" ? "wss" : "ws"
            components.path += "/ws"
            components.queryItems = [URLQueryItem(name: "clientId", value: clientId)]
            return components.url ?? server.appendingPathComponent("ws")
        }()
        self.socketURL = builtURL
        super.init()
        // The delegate reports the handshake result; the real ComfyUI server sends no
        // `connection` event of its own (the desktop's Rust bridge synthesizes one).
        self.session = URLSession(configuration: .default, delegate: self, delegateQueue: nil)
    }

    private var session: URLSession!
    let socketURL: URL

    func connect() {
        lock.lock()
        guard !stopped, task == nil else { lock.unlock(); return }
        let task = session.webSocketTask(with: URLRequest(url: socketURL, timeoutInterval: 10))
        self.task = task
        lock.unlock()
        task.resume()
        // The receive loop arms in didOpen (see the delegate below), once the
        // handshake has completed, instead of racing the open here.
    }

    func stop() {
        lock.lock()
        stopped = true
        generation += 1
        stopHeartbeatLocked()
        let task = self.task
        self.task = nil
        lock.unlock()
        task?.cancel(with: .normalClosure, reason: nil)
        // The session holds its delegate (this socket) until it is invalidated.
        session.invalidateAndCancel()
    }

    /// Back in the foreground: iOS may have dropped the connection while the app was
    /// suspended without the task noticing yet. Reconnect at once if it is down or waiting,
    /// rather than sitting out a backoff of up to 15 seconds.
    func reconnectNow() {
        lock.lock()
        guard !stopped else { lock.unlock(); return }
        if let task {
            let token = UUID()
            pingToken = token
            lock.unlock()
            task.sendPing { [weak self] error in
                guard let self, self.takePing(token) else { return }
                if error != nil { self.scheduleReconnect(from: task, after: 0) }
            }
            // A connection left half open by suspension may never answer the ping at all.
            DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [weak self] in
                guard let self, self.takePing(token) else { return }
                self.scheduleReconnect(from: task, after: 0)
            }
            return
        }
        generation += 1
        delay = 1
        lock.unlock()
        connect()
    }

    /// Reconnects after `failed` drops, with backoff. Only the live task can trigger this.
    private func scheduleReconnect(from failed: URLSessionWebSocketTask, after override: TimeInterval? = nil) {
        lock.lock()
        guard !stopped, failed === task else { lock.unlock(); return }
        stopHeartbeatLocked()
        task = nil
        state = .reconnecting
        generation += 1
        let generation = self.generation
        let wait = override ?? delay
        delay = min(delay * 2, 15)
        lock.unlock()
        failed.cancel(with: .normalClosure, reason: nil)
        onState?(.reconnecting)
        DispatchQueue.main.asyncAfter(deadline: .now() + wait) { [weak self] in
            guard let self else { return }
            self.lock.lock()
            let current = !self.stopped && self.generation == generation
            self.lock.unlock()
            if current { self.connect() }
        }
    }

    /// Runs receive on a background queue: `URLSessionWebSocketTask.receive` may invoke its
    /// completion synchronously before returning in some states, and receive() is entered
    /// while `connect()` is on the main actor. A reentrant lock there deadlocks the main thread.
    /// Each task has its own loop, which ends when that task is no longer the live one.
    private func receive(on task: URLSessionWebSocketTask) {
        queue.async { [weak self] in
            guard let self else { return }
            task.receive { [weak self] result in
                guard let self else { return }
                switch result {
                case .failure(let error):
                    NSLog("ComfySocket: receive failed: %@", error.localizedDescription)
                    let status = (task.response as? HTTPURLResponse)?.statusCode
                    if status == 401 || status == 403 {
                        self.deny(task)
                    } else {
                        self.scheduleReconnect(from: task)
                    }
                case .success(let message):
                    guard self.isLive(task) else { return }
                    self.markHeard()
                    switch message {
                    case .string(let text):
                        if let event = Self.parseEvent(text) {
                            self.handle(event, from: task)
                        }
                    case .data(let data):
                        if let frame = Self.parseBinary(data) {
                            self.onPreview?(frame)
                        }
                    @unknown default:
                        break
                    }
                    if self.isLive(task) { self.receive(on: task) }
                }
            }
        }
    }

    /// True for whichever of the pong and the timeout comes first, false for the other.
    private func takePing(_ token: UUID) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        guard pingToken == token else { return false }
        pingToken = nil
        return true
    }

    private func isLive(_ task: URLSessionWebSocketTask) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return !stopped && task === self.task
    }

    private func deny(_ task: URLSessionWebSocketTask) {
        lock.lock()
        guard !stopped, task === self.task else { lock.unlock(); return }
        stopped = true
        stopHeartbeatLocked()
        state = .denied
        lock.unlock()
        onState?(.denied)
    }

    private func markHeard() {
        lock.lock()
        lastHeard = Date()
        lock.unlock()
    }

    private func stopHeartbeatLocked() {
        heartbeatTimer?.cancel()
        heartbeatTimer = nil
    }

    private func startHeartbeatLocked(for liveTask: URLSessionWebSocketTask) {
        stopHeartbeatLocked()
        lastHeard = Date()
        let timer = DispatchSource.makeTimerSource(queue: queue)
        timer.schedule(
            deadline: .now() + Self.pingInterval,
            repeating: Self.pingInterval,
            leeway: .seconds(2)
        )
        timer.setEventHandler { [weak self, weak liveTask] in
            guard let self, let liveTask else { return }
            self.lock.lock()
            let active = !self.stopped && self.task === liveTask
            let silentFor = Date().timeIntervalSince(self.lastHeard)
            self.lock.unlock()
            guard active else { return }
            if silentFor >= Self.silenceLimit {
                self.scheduleReconnect(from: liveTask)
                return
            }
            liveTask.sendPing { [weak self] error in
                guard let self else { return }
                if error != nil {
                    self.scheduleReconnect(from: liveTask)
                } else {
                    self.markHeard()
                }
            }
        }
        heartbeatTimer = timer
        timer.resume()
    }

    private func handle(_ event: ComfyEvent, from task: URLSessionWebSocketTask) {
        if event.type == "connection" {
            switch event.data["state"]?.stringValue {
            case "connected":
                lock.lock()
                delay = 1
                state = .connected
                lock.unlock()
                onState?(.connected)
            case "denied":
                deny(task)
                return
            default:
                onState?(.reconnecting)
            }
        }
        onEvent?(event)
    }

    static func parseEvent(_ text: String) -> ComfyEvent? {
        guard let value = try? JSONDecoder().decode(JSONValue.self, from: Data(text.utf8)),
              let object = value.objectValue,
              let type = object["type"]?.stringValue,
              case .object(let data) = object["data"] ?? .object([:]) else { return nil }
        return ComfyEvent(type: type, data: data)
    }

    /// Binary preview frames: 4-byte big-endian event tag, then either format byte + jpeg/png
    /// or a metadata JSON block + payload. Mirrors the preview decoder in comfy-core/src/client.rs.
    static func parseBinary(_ data: Data) -> PreviewFrame? {
        guard data.count > 8 else { return nil }
        let (event, second): (UInt32, UInt32) = data.withUnsafeBytes { raw in
            let b = raw.bindMemory(to: UInt8.self)
            let e = UInt32(b[0]) << 24 | UInt32(b[1]) << 16 | UInt32(b[2]) << 8 | UInt32(b[3])
            let s = UInt32(b[4]) << 24 | UInt32(b[5]) << 16 | UInt32(b[6]) << 8 | UInt32(b[7])
            return (e, s)
        }
        let mime: String
        let offset: Int
        if event == 1 {
            // A 4-byte big-endian format, as ComfyUI packs it and comfy-core decodes it.
            switch second {
            case 1: mime = "image/jpeg"
            case 2: mime = "image/png"
            default: return nil
            }
            offset = 8
        } else if event == 4 {
            let length = Int(second)
            guard length >= 0, data.count >= 8 + length else { return nil }
            let metaStart = data.index(data.startIndex, offsetBy: 8)
            let metaEnd = data.index(metaStart, offsetBy: length)
            guard let metadata = try? JSONDecoder().decode(JSONValue.self, from: data[metaStart..<metaEnd]),
                  let imageType = metadata.objectValue?["image_type"]?.stringValue,
                  ["image/png", "image/jpeg", "image/webp"].contains(imageType) else { return nil }
            mime = imageType
            offset = 8 + length
        } else {
            return nil
        }
        guard data.count > offset else { return nil }
        let payloadStart = data.index(data.startIndex, offsetBy: offset)
        return PreviewFrame(mime: mime, imageData: Data(data[payloadStart..<data.endIndex]), step: 0)
    }
}

extension ComfySocket {
    func urlSession(_ session: URLSession, webSocketTask: URLSessionWebSocketTask, didOpenWithProtocol proto: String?) {
        NSLog("ComfySocket: opened, protocol: %@", proto ?? "none")
        lock.lock()
        guard !stopped, webSocketTask === task else { lock.unlock(); return }
        delay = 1
        state = .connected
        startHeartbeatLocked(for: webSocketTask)
        lock.unlock()
        // Arm the receive loop only now that the handshake completed. Arming it
        // before open left task state where the first receive could stall with
        // the socket reading connected and no event ever delivered.
        receive(on: webSocketTask)
        onState?(.connected)
    }

    func urlSession(_ session: URLSession, webSocketTask: URLSessionWebSocketTask, didCloseWith closeCode: URLSessionWebSocketTask.CloseCode, reason: Data?) {
        NSLog("ComfySocket: closed with code %d", closeCode.rawValue)
        // A refused handshake never reaches didOpen, so it never arms a receive
        // loop to report the failure: check the handshake status here instead.
        let status = (webSocketTask.response as? HTTPURLResponse)?.statusCode
        if status == 401 || status == 403 {
            deny(webSocketTask)
        } else {
            scheduleReconnect(from: webSocketTask)
        }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        // Transport failures during the initial handshake (connection refused, DNS, TLS,
        // timeout, or non-101 HTTP response) never reach didOpen and may skip didCloseWith.
        // Without this delegate hook, `self.task` stays non-nil and reconnects stall forever.
        guard let webSocketTask = task as? URLSessionWebSocketTask else { return }
        let status = (webSocketTask.response as? HTTPURLResponse)?.statusCode
        if status == 401 || status == 403 {
            deny(webSocketTask)
        } else {
            scheduleReconnect(from: webSocketTask)
        }
    }
}
