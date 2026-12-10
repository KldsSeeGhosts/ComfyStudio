import CryptoKit
import Foundation

// MARK: - JSON value

/// A JSON value with stable equality and ordering, mirroring `Json` in src/types.ts.
indirect enum JSONValue: Equatable, Hashable, Sendable {
    case null
    case bool(Bool)
    case number(Double)
    case largeUnsigned(UInt64)
    case string(String)
    case array([JSONValue])
    case object([String: JSONValue])

    private static let firstLargeUnsigned: UInt64 = 1 << 53
}

extension JSONValue: Codable {
    init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        if container.decodeNil() { self = .null }
        else if let value = try? container.decode(Bool.self) { self = .bool(value) }
        else if let value = try? container.decode(Double.self) {
            if value >= Double(Self.firstLargeUnsigned), let integer = try? container.decode(UInt64.self) {
                self = .largeUnsigned(integer)
            } else {
                self = .number(value)
            }
        }
        else if let value = try? container.decode(String.self) { self = .string(value) }
        else if let value = try? container.decode([JSONValue].self) { self = .array(value) }
        else if let value = try? container.decode([String: JSONValue].self) { self = .object(value) }
        else { throw DecodingError.dataCorruptedError(in: container, debugDescription: "Unsupported JSON value") }
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        switch self {
        case .null: try container.encodeNil()
        case .bool(let value): try container.encode(value)
        case .number(let value): try container.encode(value)
        case .largeUnsigned(let value): try container.encode(value)
        case .string(let value): try container.encode(value)
        case .array(let value): try container.encode(value)
        case .object(let value): try container.encode(value)
        }
    }
}

extension JSONValue {
    var isNull: Bool { if case .null = self { return true }; return false }

    var stringValue: String? {
        if case .string(let value) = self { return value }
        return nil
    }

    var numberValue: Double? {
        switch self {
        case .number(let value): return value
        case .largeUnsigned(let value): return Double(value)
        default: return nil
        }
    }

    var unsignedValue: UInt64? {
        switch self {
        case .number(let value): return UInt64(exactly: value)
        case .largeUnsigned(let value): return value
        default: return nil
        }
    }

    /// Small integers share the same representation as existing numeric controls.
    static func unsignedNumber(_ value: UInt64) -> JSONValue {
        value < Self.firstLargeUnsigned ? .number(Double(value)) : .largeUnsigned(value)
    }

    var boolValue: Bool? {
        if case .bool(let value) = self { return value }
        return nil
    }

    var arrayValue: [JSONValue]? {
        if case .array(let value) = self { return value }
        return nil
    }

    var objectValue: [String: JSONValue]? {
        if case .object(let value) = self { return value }
        return nil
    }

    /// The JS typeof reading used to classify controls.
    var jsType: String {
        switch self {
        case .null: return "object"
        case .bool: return "boolean"
        case .number, .largeUnsigned: return "number"
        case .string: return "string"
        case .array, .object: return "object"
        }
    }
}

// MARK: - Canonical JSON

enum CanonicalJSON {
    static let maxBytes = 8 * 1024 * 1024
    static let maxDepth = 128
    static let maxValueCount = 250_000

    /// Canonical JSON: sorted object keys, compact separators. Byte-matches `canonicalJson`
    /// in src/savedState.ts so hashes agree across desktop and iOS.
    static func serialize(_ value: JSONValue) throws -> String {
        var output = ""
        var count = 1
        try serialize(value, into: &output, depth: 0, count: &count)
        return output
    }

    private static func serialize(_ value: JSONValue, into output: inout String, depth: Int, count: inout Int) throws {
        guard depth <= maxDepth else { throw ComfyError.workflow("This workflow is nested too deeply (128 levels maximum).") }
        count += 1
        guard count <= maxValueCount else { throw ComfyError.workflow("This workflow contains too many values (250,000 maximum).") }
        switch value {
        case .null:
            output += "null"
        case .bool(let bool):
            output += bool ? "true" : "false"
        case .number(let number):
            output += try jsonNumber(number)
        case .largeUnsigned(let number):
            output += String(number)
        case .string(let string):
            output += jsonEscaped(string)
        case .array(let items):
            output += "["
            for (index, item) in items.enumerated() {
                if index > 0 { output += "," }
                try serialize(item, into: &output, depth: depth + 1, count: &count)
            }
            output += "]"
        case .object(let items):
            output += "{"
            for (index, key) in items.keys.sorted().enumerated() {
                if index > 0 { output += "," }
                output += jsonEscaped(key) + ":"
                try serialize(items[key]!, into: &output, depth: depth + 1, count: &count)
            }
            output += "}"
        }
        guard output.utf8.count <= maxBytes else { throw ComfyError.workflow("This workflow is too large (8 MiB maximum).") }
    }

    /// JavaScript `JSON.stringify` number formatting, which Swift's description matches for
    /// integral doubles and plain decimals in the ranges workflow values use.
    private static func jsonNumber(_ number: Double) throws -> String {
        if number.isNaN || number.isInfinite {
            throw ComfyError.workflow("Workflow data must contain only JSON values.")
        }
        if let integer = Int64(exactly: number) { return String(integer) }
        if let integer = UInt64(exactly: number) { return String(integer) }
        return String(number)
    }

    private static func jsonEscaped(_ string: String) -> String {
        var result = "\""
        for scalar in string.unicodeScalars {
            switch scalar {
            case "\"": result += "\\\""
            case "\\": result += "\\\\"
            case "\n": result += "\\n"
            case "\r": result += "\\r"
            case "\t": result += "\\t"
            case let scalar where scalar.value < 0x20:
                result += String(format: "\\u%04x", scalar.value)
            default:
                result.unicodeScalars.append(scalar)
            }
        }
        return result + "\""
    }
}

// MARK: - Hashing

enum SavedState {
    /// `sha256:v1:<hex>` of canonical JSON, matching `savedStateSignature` in src/savedState.ts.
    static func signature(_ value: JSONValue) throws -> String {
        let canonical = try CanonicalJSON.serialize(value)
        let digest = SHA256.hash(data: Data(canonical.utf8))
        let hex = digest.map { String(format: "%02x", $0) }.joined()
        return "sha256:v1:\(hex)"
    }

    static func isSignature(_ value: String?) -> Bool {
        guard let value, value.hasPrefix("sha256:v1:") else { return false }
        let hex = String(value.dropFirst("sha256:v1:".count))
        return hex.count == 64 && hex.allSatisfy { $0.isASCII && ($0.isHexDigit && !$0.isUppercase) }
    }
}

// MARK: - Errors

enum ComfyError: LocalizedError {
    case transport(String)
    case server(status: Int, message: String, code: String?)
    case workflow(String)
    case fileExists(String)
    case fileConflict(String)

    var errorDescription: String? {
        switch self {
        case .transport(let message): return message
        case .server(let status, let message, _):
            if status == 401 || status == 403 {
                return "Authentication denied (\(status)). Check your server's access policy; the studio will not retry."
            }
            return message
        case .workflow(let message): return message
        case .fileExists(let path): return "\(ComfyError.baseName(path)) is already on the server."
        case .fileConflict(let path):
            return "\(ComfyError.baseName(path)) changed on the server or its original version is unknown. Save a new copy to keep your edits, or remove the local copy and reload before updating."
        }
    }

    var httpStatus: Int? {
        if case .server(let status, _, _) = self { return status }
        return nil
    }

    var errorCode: String? {
        if case .server(_, _, let code) = self { return code }
        return nil
    }

    static func baseName(_ path: String) -> String {
        let file = path.split(separator: "/").last.map(String.init) ?? path
        return file.hasSuffix(".json") ? String(file.dropLast(5)) : file
    }
}
