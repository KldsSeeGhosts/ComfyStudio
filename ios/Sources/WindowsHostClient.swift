import Foundation
import Security

struct WindowsHostEnrollment: Codable {
    let origin: URL
    let token: String

    init(address: String, token: String) throws {
        let address = address.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let parts = URLComponents(string: address),
              parts.scheme?.lowercased() == "https", let host = parts.host, !host.isEmpty,
              parts.user == nil, parts.password == nil, parts.query == nil, parts.fragment == nil,
              parts.percentEncodedPath.isEmpty || parts.percentEncodedPath == "/",
              let origin = parts.url else {
            throw WindowsHostError.message("Enter the dedicated HTTPS controller address without a path or credentials.")
        }
        let token = token.trimmingCharacters(in: .whitespacesAndNewlines)
        guard token.utf8.count == 64,
              token.utf8.allSatisfy({ (48...57).contains($0) || (97...102).contains($0) }) else {
            throw WindowsHostError.message("Enter the 64-character device credential from the controller operator.")
        }
        self.origin = origin
        self.token = token
    }

    // Store the origin with the credential so changing an address cannot reuse a saved token.
    private static var key: [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: "com.kidsseeghosts.comfy-studio.windows-host",
         kSecAttrAccount as String: "device"]
    }

    static func load() throws -> Self? {
        let query = key.merging([kSecReturnData as String: true]) { _, new in new }
        var result: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess, let data = result as? Data else {
            throw WindowsHostError.message("Could not read the controller enrollment from Keychain.")
        }
        let saved = try JSONDecoder().decode(Self.self, from: data)
        return try Self(address: saved.origin.absoluteString, token: saved.token)
    }

    func save() throws {
        let data = try JSONEncoder().encode(self)
        let attributes = [kSecValueData as String: data]
        var status = SecItemUpdate(Self.key as CFDictionary, attributes as CFDictionary)
        if status == errSecItemNotFound {
            var item = Self.key
            item[kSecValueData as String] = data
            item[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
            status = SecItemAdd(item as CFDictionary, nil)
        }
        guard status == errSecSuccess else {
            throw WindowsHostError.message("Could not save the controller enrollment in Keychain.")
        }
    }

    static func remove() throws {
        let status = SecItemDelete(key as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else {
            throw WindowsHostError.message("Could not remove the controller enrollment from Keychain.")
        }
    }
}

enum WindowsHostError: LocalizedError {
    case message(String)

    var errorDescription: String? {
        switch self { case .message(let message): message }
    }
}

struct WindowsHostClient {
    enum Action: String {
        case status, start, stop

        var method: String { self == .status ? "GET" : "POST" }
        var timeout: TimeInterval {
            switch self {
            case .status, .stop: 25
            case .start: 135
            }
        }
    }

    enum State: String, Decodable {
        case active, inactive, activating

        var label: String {
            switch self {
            case .active: "Running"
            case .inactive: "Stopped"
            case .activating: "Starting"
            }
        }
    }

    private struct Reply: Decodable {
        let state: State?
        let error: String?
    }

    private let enrollment: WindowsHostEnrollment

    init(enrollment: WindowsHostEnrollment) {
        self.enrollment = enrollment
    }

    func request(for action: Action) -> URLRequest {
        let url = enrollment.origin.appending(path: "v1").appending(path: action.rawValue)
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: action.timeout)
        request.httpMethod = action.method
        request.setValue("Bearer \(enrollment.token)", forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        return request
    }

    func perform(_ action: Action) async throws -> State {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.timeoutIntervalForRequest = action.timeout
        configuration.timeoutIntervalForResource = action.timeout
        configuration.waitsForConnectivity = false
        configuration.tlsMinimumSupportedProtocolVersion = .TLSv12
        configuration.httpShouldSetCookies = false
        configuration.urlCredentialStorage = nil
        let session = URLSession(configuration: configuration, delegate: WindowsHostNoRedirects(), delegateQueue: nil)
        defer { session.invalidateAndCancel() }

        do {
            let (bytes, response) = try await session.bytes(for: request(for: action))
            guard let http = response as? HTTPURLResponse else {
                throw WindowsHostError.message("The controller returned an invalid response.")
            }
            switch http.statusCode {
            case 300..<400:
                throw WindowsHostError.message("The controller redirected the request. Check its HTTPS address.")
            case 401, 403:
                throw WindowsHostError.message("The controller denied this credential. Check your enrollment.")
            default:
                break
            }
            var data = Data()
            for try await byte in bytes {
                guard data.count < 8_192 else {
                    throw WindowsHostError.message("The controller response exceeded the size limit.")
                }
                data.append(byte)
            }
            guard let reply = try? JSONDecoder().decode(Reply.self, from: data) else {
                throw WindowsHostError.message("The controller returned HTTP \(http.statusCode) with an invalid response.")
            }
            if http.statusCode == 200, let state = reply.state { return state }
            throw WindowsHostError.message(reply.error ?? "The controller returned HTTP \(http.statusCode).")
        } catch let error as URLError where error.code == .timedOut {
            throw WindowsHostError.message("The connection to the controller timed out. Check status before retrying.")
        }
    }
}

final class WindowsHostNoRedirects: NSObject, URLSessionTaskDelegate {
    func urlSession(
        _ session: URLSession,
        task: URLSessionTask,
        willPerformHTTPRedirection response: HTTPURLResponse,
        newRequest request: URLRequest,
        completionHandler: @escaping @Sendable (URLRequest?) -> Void
    ) {
        completionHandler(nil)
    }
}
