import Foundation

// MARK: - Server client (mirrors src/client.ts)

/// One HTTP client per app; all ComfyUI JSON goes through `request`.
final class ComfyClient: Sendable {
    let server: URL
    private let session: URLSession

    /// Shared no-cache session: ComfyUI responses are dynamic; a warmed URL cache must never
    /// delay or deadlock `URLSession.data(for:)` on the main actor.
    static let sharedSession: URLSession = {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.requestCachePolicy = .reloadIgnoringLocalCacheData
        configuration.urlCache = nil
        return URLSession(configuration: configuration)
    }()

    init(server: String, session: URLSession = ComfyClient.sharedSession) throws {
        self.server = try Self.normalizeServer(server)
        self.session = session
    }

    /// Trim, require http/https, reject credentials and query/hash, strip one trailing slash.
    static func normalizeServer(_ value: String) throws -> URL {
        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        guard var components = URLComponents(string: trimmed),
              let scheme = components.scheme?.lowercased(), ["http", "https"].contains(scheme),
              let url = components.url else {
            throw ComfyError.workflow("Use a complete HTTP or HTTPS server URL.")
        }
        if !(components.user ?? "").isEmpty || !(components.password ?? "").isEmpty {
            throw ComfyError.workflow("Do not put credentials in the server URL.")
        }
        if !(components.query ?? "").isEmpty || !(components.fragment ?? "").isEmpty {
            throw ComfyError.workflow("Remove the query and fragment from the server URL.")
        }
        if url.path.hasSuffix("/") {
            components.path = String(url.path.dropLast())
        }
        guard let normalized = components.url else {
            throw ComfyError.workflow("Use a complete HTTP or HTTPS server URL.")
        }
        return normalized
    }

    // MARK: Request core

    func request(_ path: String, method: String = "GET", body: JSONValue? = nil, timeout: TimeInterval = 65) async throws -> JSONValue {
        guard let url = URL(string: path, relativeTo: server)?.absoluteURL else {
            throw ComfyError.transport("Invalid request path: \(path)")
        }
        var request = URLRequest(url: url)
        request.httpMethod = method
        request.timeoutInterval = timeout
        if let body {
            request.httpBody = Data(try CanonicalJSON.serialize(body).utf8)
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        let (data, response) = try await Self.transport(request, session: session)
        guard let http = response as? HTTPURLResponse else {
            throw ComfyError.transport("The server did not answer with HTTP.")
        }
        if http.statusCode == 401 || http.statusCode == 403 {
            throw ComfyError.server(status: http.statusCode, message: "Authentication denied.", code: nil)
        }
        let value = (try? JSONDecoder().decode(JSONValue.self, from: data)) ?? .object(["message": .string(String(data: data, encoding: .utf8) ?? "")])
        guard (200..<300).contains(http.statusCode) else {
            var object = value.objectValue ?? [:]
            object["status"] = .number(Double(http.statusCode))
            if let error = object["error"]?.stringValue, object["message"] == nil {
                object["message"] = .string(error)
            }
            let code = object["code"]?.stringValue
            let message = object["message"]?.stringValue ?? "ComfyUI returned \(http.statusCode)."
            if http.statusCode == 409 { throw ComfyError.fileExists(path) }
            throw ComfyError.server(status: http.statusCode, message: message, code: code)
        }
        return value
    }

    /// One retry-free transport hop with bounded total time, matching the desktop's no-retry policy.
    static func transport(_ request: URLRequest, session: URLSession) async throws -> (Data, URLResponse) {
        do {
            return try await session.data(for: request)
        } catch let error as URLError {
            if Task.isCancelled || error.code == .cancelled { throw CancellationError() }
            throw ComfyError.transport("Cannot reach ComfyUI. Check that the server is running and this device is connected to Tailscale. (\(error.localizedDescription))")
        }
    }

    // MARK: Endpoints

    func objectInfo() async throws -> NodeDefinitions {
        let value = try await request("/object_info")
        let (definitions, skipped) = NodeDefinition.parseDefinitions(value)
        if skipped > 0 {
            NSLog("ComfyClient: skipped %d node definitions that could not be read", skipped)
        }
        return definitions
    }

    func queue() async throws -> ComfyQueue {
        let data = try await rawRequest("/queue", method: "GET", body: nil)
        return try JSONDecoder().decode(ComfyQueue.self, from: data)
    }

    func history(maxItems: Int? = nil) async throws -> [String: HistoryEntry] {
        let path = maxItems.map { "/history?max_items=\($0)" } ?? "/history"
        let data = try await rawRequest(path, method: "GET", body: nil)
        return try JSONDecoder().decode([String: HistoryEntry].self, from: data)
    }

    func historyEntry(_ promptId: String) async throws -> HistoryEntry? {
        let data = try await rawRequest("/history/\(promptId)", method: "GET", body: nil)
        return try JSONDecoder().decode([String: HistoryEntry].self, from: data)[promptId]
    }

    struct Submission: Decodable {
        let promptId: String?
        let nodeErrors: [String: JSONValue]?

        enum CodingKeys: String, CodingKey {
            case promptId = "prompt_id"
            case nodeErrors = "node_errors"
        }
    }

    @discardableResult
    func submit(_ payload: SubmittedPrompt) async throws -> Submission {
        let encoder = JSONEncoder()
        let body = try encoder.encode(payload)
        let value = try await rawRequest("/prompt", method: "POST", body: body)
        return try JSONDecoder().decode(Submission.self, from: value)
    }

    /// Returns the server's raw reply for endpoints that need their own decoding.
    func rawRequest(_ path: String, method: String, body: Data?, timeout: TimeInterval = 65) async throws -> Data {
        guard let url = URL(string: path, relativeTo: server)?.absoluteURL else {
            throw ComfyError.transport("Invalid request path: \(path)")
        }
        var request = URLRequest(url: url)
        request.httpMethod = method
        request.timeoutInterval = timeout
        if let body {
            request.httpBody = body
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        let (data, response) = try await Self.transport(request, session: session)
        guard let http = response as? HTTPURLResponse else {
            throw ComfyError.transport("The server did not answer with HTTP.")
        }
        if http.statusCode == 401 || http.statusCode == 403 {
            throw ComfyError.server(status: http.statusCode, message: "Authentication denied.", code: nil)
        }
        guard (200..<300).contains(http.statusCode) else {
            let value = (try? JSONDecoder().decode(JSONValue.self, from: data))
            let object = value?.objectValue ?? [:]
            let message = object["message"]?.stringValue
                ?? object["error"]?.stringValue
                ?? String(data: data, encoding: .utf8)
                ?? "ComfyUI returned \(http.statusCode)."
            if http.statusCode == 409 { throw ComfyError.fileExists(path) }
            throw ComfyError.server(status: http.statusCode, message: message, code: object["code"]?.stringValue)
        }
        return data
    }

    func interrupt(promptId: String) async throws {
        try await request("/interrupt", method: "POST", body: .object(["prompt_id": .string(promptId)]))
    }

    func deleteQueued(promptId: String) async throws {
        try await request("/queue", method: "POST", body: .object(["delete": .array([.string(promptId)])]))
    }

    /// The first call to a server. A short timeout, so a wrong address or a sleeping server
    /// fails in seconds instead of after the 65 second request ceiling.
    func systemStats(timeout: TimeInterval = 10) async throws -> ServerStats {
        let data = try await rawRequest("/system_stats", method: "GET", body: nil, timeout: timeout)
        return try JSONDecoder().decode(ServerStats.self, from: data)
    }

    // MARK: Assets

    func viewURL(for asset: Asset) -> URL? {
        var components = URLComponents(url: server, resolvingAgainstBaseURL: false)
        components?.path += "/view"
        components?.queryItems = [
            URLQueryItem(name: "filename", value: asset.filename),
            URLQueryItem(name: "subfolder", value: asset.subfolder),
            URLQueryItem(name: "type", value: asset.type),
        ]
        return components?.url
    }

    static let maxAssetBytes = 128 * 1024 * 1024

    /// Streams one asset with the 128 MiB cap. No disk cache on iOS v1: the system cache and
    /// Photos library cover the viewer and gallery use cases.
    func fetchAsset(_ asset: Asset) async throws -> Data {
        guard let url = viewURL(for: asset) else {
            throw ComfyError.transport("Invalid asset path.")
        }
        let request = URLRequest(url: url, timeoutInterval: 65)
        let (data, response) = try await Self.transport(request, session: session)
        guard let http = response as? HTTPURLResponse else {
            throw ComfyError.transport("The server did not answer with HTTP.")
        }
        guard (200..<300).contains(http.statusCode) else {
            // Keep the status so callers can tell a missing file (404) from a server error.
            throw ComfyError.server(
                status: http.statusCode,
                message: "The original is unavailable. Start the server or restore its output file.",
                code: nil
            )
        }
        guard data.count <= Self.maxAssetBytes else {
            throw ComfyError.transport("This original is too large to display (128 MiB maximum).")
        }
        return data
    }

    // MARK: Upload

    func uploadImage(data: Data, filename: String, mime: String) async throws -> (name: String, subfolder: String) {
        guard data.count <= 64 * 1024 * 1024 else {
            throw ComfyError.transport("This reference image is too large to upload (64 MiB maximum).")
        }
        let boundary = UUID().uuidString
        guard let url = URL(string: "/upload/image", relativeTo: server)?.absoluteURL else {
            throw ComfyError.transport("Invalid upload path.")
        }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.timeoutInterval = 65
        request.setValue("multipart/form-data; boundary=\(boundary)", forHTTPHeaderField: "Content-Type")
        var body = Data()
        func field(_ name: String, _ value: String) {
            body.append(Data("--\(boundary)\r\nContent-Disposition: form-data; name=\"\(name)\"\r\n\r\n\(value)\r\n".utf8))
        }
        field("type", "input")
        body.append(Data("--\(boundary)\r\nContent-Disposition: form-data; name=\"image\"; filename=\"\(filename)\"\r\nContent-Type: \(mime)\r\n\r\n".utf8))
        body.append(data)
        body.append(Data("\r\n--\(boundary)--\r\n".utf8))
        request.httpBody = body
        let (payload, response) = try await Self.transport(request, session: session)
        guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode) else {
            throw ComfyError.transport("The upload failed.")
        }
        let value = try JSONDecoder().decode(JSONValue.self, from: payload)
        guard let object = value.objectValue, let name = object["name"]?.stringValue else {
            throw ComfyError.transport("The upload returned no file name.")
        }
        return (name, object["subfolder"]?.stringValue ?? "")
    }

    // MARK: Helper routes and tag list

    func helperInstalled() async throws -> Bool {
        do {
            let status = try await request("/comfy-studio/status")
            return status.objectValue?["delete"]?.boolValue == true
        } catch let error as ComfyError where error.httpStatus == 404 {
            return false
        }
    }

    func deleteGeneratedFile(_ asset: Asset, promptId: String) async throws {
        do {
            try await request("/comfy-studio/delete", method: "POST", body: .object([
                "filename": .string(asset.filename),
                "subfolder": .string(asset.subfolder),
                "type": .string(asset.type),
                "prompt_id": .string(promptId),
            ]))
        } catch let error as ComfyError where error.httpStatus == 404 && error.errorCode == "missing" {
            return // Already gone counts as deleted.
        }
    }

    func tagCsv() async throws -> String? {
        do {
            let data = try await rawRequest("/autocomplete-plus/csv/danbooru/tags/base", method: "GET", body: nil)
            guard data.count <= 8 * 1024 * 1024 else {
                throw ComfyError.transport("The tag list is too large (8 MiB maximum).")
            }
            if let wrapped = try? JSONDecoder().decode(JSONValue.self, from: data),
               let csv = wrapped.objectValue?["message"]?.stringValue {
                return csv
            }
            guard let csv = String(data: data, encoding: .utf8) else {
                throw ComfyError.transport("The tag list is not UTF-8 text.")
            }
            return csv
        } catch let error as ComfyError where error.httpStatus == 404 {
            return nil
        }
    }

    // MARK: User files

    func listFiles(directory: String) async throws -> [String] {
        do {
            let value = try await request("/userdata?dir=\(directory)&recurse=true")
            return (value.arrayValue ?? []).compactMap(\.stringValue).filter { $0.hasSuffix(".json") }
        } catch let error as ComfyError where error.httpStatus == 404 {
            return [] // The folder is created by the first save.
        }
    }

    func readServerFile(_ path: String) async throws -> JSONValue {
        try await request("/userdata/\(path.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? path)")
    }

    func writeServerFile(_ path: String, value: JSONValue, overwrite: Bool) async throws {
        let encoded = path.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? path
        try await request("/userdata/\(encoded)?overwrite=\(overwrite)", method: "POST", body: value)
    }

    func backupPath(for path: String, now: Date = Date()) -> String {
        let components = Calendar.current.dateComponents([.year, .month, .day, .hour, .minute, .second], from: now)
        let nanosecond = Calendar.current.dateComponents([.nanosecond], from: now).nanosecond ?? 0
        let stamp = String(format: "%04d%02d%02d-%02d%02d%02d-%03d",
                           components.year ?? 0, components.month ?? 0, components.day ?? 0,
                           components.hour ?? 0, components.minute ?? 0, components.second ?? 0, nanosecond / 1_000_000)
        return "comfy-studio/backups/\(Self.safeName(ComfyError.baseName(path)))-\(stamp).json"
    }

    private static let reservedNameRegex = try? NSRegularExpression(
        pattern: "^(con|prn|aux|nul|com[1-9]|lpt[1-9])(?:\\.|$)",
        options: [.caseInsensitive, .anchorsMatchLines]
    )

    /// Letters, numbers, spaces and `._()-`, matching `safeName` in src/serverFiles.ts.
    static func safeName(_ value: String) -> String {
        let allowed = Set("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 ._()-")
        var stem = value.precomposedStringWithCanonicalMapping.filter { allowed.contains($0) }
        while stem.contains("  ") { stem = stem.replacingOccurrences(of: "  ", with: " ") }
        while stem.hasPrefix(".") || stem.hasPrefix(" ") { stem = String(stem.dropFirst()) }
        let range = NSRange(stem.startIndex..., in: stem)
        if Self.reservedNameRegex?.firstMatch(in: stem, options: [], range: range) != nil {
            stem = "_" + stem
        }
        var bytes = 0
        var cleaned = ""
        for character in stem.prefix(80) {
            let size = String(character).utf8.count
            if bytes + size > 200 { break }
            bytes += size
            cleaned.append(character)
        }
        while cleaned.hasSuffix(".") || cleaned.hasSuffix(" ") { cleaned = String(cleaned.dropLast()) }
        return cleaned.isEmpty ? "Untitled" : cleaned
    }
}
