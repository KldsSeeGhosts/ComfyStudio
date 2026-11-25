import Foundation

// MARK: - WebSocket events (mirrors subscribe + preview decoding in src/client.ts and lib.rs)

struct ComfyEvent: Sendable {
    var type: String
    var data: [String: JSONValue]
}

/// Live preview state decoded from the socket's binary frames.
struct PreviewFrame: Equatable, Sendable {
    var dataURL: String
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
    private var task: URLSessionWebSocketTask?
    private var timer: Timer?
    private var delay: TimeInterval = 1
    private let lock = NSLock()
    private var stopped = false
    private(set) var state: ConnectionState = .reconnecting

    var onEvent: ((ComfyEvent) -> Void)?
    var onPreview: ((PreviewFrame) -> Void)?
    var onState: ((ConnectionState) -> Void)?

    init(server: URL, clientId: String) {
        self.server = server
        self.clientId = clientId
        var components = URLComponents(url: server, resolvingAgainstBaseURL: false)!
        if components.scheme == "https" { components.scheme = "wss" }
        else { components.scheme = "ws" }
        components.path += "/ws"
        components.queryItems = [URLQueryItem(name: "clientId", value: clientId)]
        self.socketURL = components.url!
        super.init()
        // The delegate reports the handshake result; the real ComfyUI server sends no
        // `connection` event of its own (the desktop's Rust bridge synthesizes one).
        self.session = URLSession(configuration: .default, delegate: self, delegateQueue: nil)
    }

    private var session: URLSession!
    let socketURL: URL

    func connect() {
        lock.lock()
        guard !stopped else { lock.unlock(); return }
        let task = session.webSocketTask(with: socketURL)
        self.task = task
        stopped = false
        lock.unlock()
        task.resume()
        receive()
    }

    func stop() {
        lock.lock()
        stopped = true
        let task = self.task
        timer?.invalidate()
        lock.unlock()
        task?.cancel(with: .normalClosure, reason: nil)
    }

    private func scheduleReconnect() {
        lock.lock()
        guard !stopped else { lock.unlock(); return }
        state = .reconnecting
        let delay = self.delay
        self.delay = min(self.delay * 2, 15)
        let task = self.task
        lock.unlock()
        onState?(.reconnecting)
        DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in
            guard let self else { return }
            self.lock.lock()
            let stopped = self.stopped
            self.lock.unlock()
            if !stopped {
                task?.cancel(with: .normalClosure, reason: nil)
                self.connect()
            }
        }
    }

    /// Runs receive on a background queue: `URLSessionWebSocketTask.receive` may invoke its
    /// completion synchronously before returning in some states, and receive() is entered
    /// while `connect()` is on the main actor. A reentrant lock there deadlocks the main thread.
    private func receive() {
        lock.lock()
        let task = self.task
        lock.unlock()
        let queue = DispatchQueue(label: "com.kidsseeghosts.comfy-studio.socket", qos: .userInitiated)
        queue.async { [weak self] in
            guard let self else { return }
            task?.receive { [weak self] result in
                guard let self else { return }
                switch result {
                case .failure(let error):
                    NSLog("ComfySocket: receive failed: %@", error.localizedDescription)
                    self.scheduleReconnect()
                case .success(let message):
                    switch message {
                    case .string(let text):
                        if let event = Self.parseEvent(text) {
                            self.handle(event)
                        }
                    case .data(let data):
                        if let frame = Self.parseBinary(data) {
                            self.onPreview?(frame)
                        }
                    @unknown default:
                        break
                    }
                    self.lock.lock()
                    let stopped = self.stopped
                    self.lock.unlock()
                    if !stopped { self.receive() }
                }
            }
        }
    }

    private func handle(_ event: ComfyEvent) {
        if event.type == "connection" {
            switch event.data["state"]?.stringValue {
            case "connected":
                lock.lock()
                delay = 1
                state = .connected
                lock.unlock()
                onState?(.connected)
            case "denied":
                lock.lock()
                stopped = true
                state = .denied
                lock.unlock()
                onState?(.denied)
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
        let bytes = [UInt8](data)
        guard bytes.count > 8 else { return nil }
        let event = UInt32(bytes[0]) << 24 | UInt32(bytes[1]) << 16 | UInt32(bytes[2]) << 8 | UInt32(bytes[3])
        var mime: String
        var offset: Int
        if event == 1 {
            // A 4-byte big-endian format, as ComfyUI packs it and comfy-core decodes it.
            let format = UInt32(bytes[4]) << 24 | UInt32(bytes[5]) << 16 | UInt32(bytes[6]) << 8 | UInt32(bytes[7])
            switch format {
            case 1: mime = "image/jpeg"
            case 2: mime = "image/png"
            default: return nil
            }
            offset = 8
        } else if event == 4 {
            let length = Int(UInt32(bytes[4]) << 24 | UInt32(bytes[5]) << 16 | UInt32(bytes[6]) << 8 | UInt32(bytes[7]))
            guard length >= 0, bytes.count >= 8 + length else { return nil }
            guard let metadata = try? JSONDecoder().decode(JSONValue.self, from: Data(bytes[8..<8 + length])),
                  let imageType = metadata.objectValue?["image_type"]?.stringValue,
                  ["image/png", "image/jpeg", "image/webp"].contains(imageType) else { return nil }
            mime = imageType
            offset = 8 + length
        } else {
            return nil
        }
        guard bytes.count > offset else { return nil }
        let payload = Data(bytes[offset...])
        return PreviewFrame(dataURL: "data:\(mime);base64,\(payload.base64EncodedString())", step: 0)
    }
}

extension ComfySocket {
    func urlSession(_ session: URLSession, webSocketTask: URLSessionWebSocketTask, didOpenWithProtocol proto: String?) {
        NSLog("ComfySocket: opened, protocol: %@", proto ?? "none")
        lock.lock()
        delay = 1
        state = .connected
        lock.unlock()
        onState?(.connected)
    }

    func urlSession(_ session: URLSession, webSocketTask: URLSessionWebSocketTask, didCloseWith closeCode: URLSessionWebSocketTask.CloseCode, reason: Data?) {
        NSLog("ComfySocket: closed with code %d", closeCode.rawValue)
        scheduleReconnect()
    }
}
