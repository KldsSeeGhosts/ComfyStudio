import Foundation

// MARK: - Danbooru tags (mirrors src/tags.ts)

struct DanbooruTag: Identifiable, Equatable, Sendable {
    var id: String { name }
    var name: String
    var category: Int
    var count: Int
    var aliases: [String]

    var categoryName: String { Self.categoryNames[category] ?? "general" }

    static let categoryNames: [Int: String] = [
        0: "general", 1: "artist", 3: "copyright", 4: "character", 5: "meta",
    ]
}

struct TagSuggestion: Identifiable, Equatable, Sendable {
    var id: String { tag.name }
    var tag: DanbooruTag
    /// The alias that matched, when the name itself did not.
    var matchedAlias: String?
}

enum TagIndex {
    /// Lowercase, escapes dropped, runs of spaces/underscores as one underscore.
    static func searchKey(_ text: String) -> String {
        text.lowercased()
            .replacingOccurrences(of: "\\", with: "")
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .replacingOccurrences(of: "[\\s_]+", with: "_", options: .regularExpression)
    }

    /// Parses `tag,category,count,alias` rows ordered by post count, most used first.
    static func parse(csv: String) -> [DanbooruTag] {
        var tags: [DanbooruTag] = []
        for line in csv.split(separator: "\n", omittingEmptySubsequences: true) {
            let fields = splitCsvLine(String(line))
            guard fields.count >= 2 else { continue }
            let name = fields[0]
            guard !name.isEmpty else { continue }
            let category = Int(fields.count > 1 ? fields[1].trimmingCharacters(in: .whitespaces) : "") ?? 0
            let count = Int(fields.count > 2 ? fields[2].trimmingCharacters(in: .whitespaces) : "") ?? 0
            var aliases: [String] = []
            if fields.count > 3 {
                aliases = fields[3].split(separator: ",").map {
                    $0.trimmingCharacters(in: .whitespaces)
                }.filter { !$0.isEmpty }
            }
            tags.append(DanbooruTag(name: name, category: category, count: count, aliases: aliases))
        }
        return tags
    }

    private static func splitCsvLine(_ line: String) -> [String] {
        var fields: [String] = []
        var field = ""
        var quoted = false
        for character in line {
            if quoted {
                if character == "\"" {
                    quoted = false
                } else {
                    field.append(character)
                }
            } else if character == "\"" {
                quoted = true
            } else if character == "," {
                fields.append(field)
                field = ""
            } else {
                field.append(character)
            }
        }
        fields.append(field)
        return fields
    }

    /// Starts-with first, then word-start matches, then alias starts-with, then contains;
    /// each group keeps most used first.
    static func search(_ tags: [DanbooruTag], query: String, limit: Int = 8, used: Set<String> = []) -> [TagSuggestion] {
        let key = searchKey(query)
        guard key.count >= 2 else { return [] }
        var nameStarts: [TagSuggestion] = []
        var wordStarts: [TagSuggestion] = []
        var aliasStarts: [TagSuggestion] = []
        var contains: [TagSuggestion] = []
        for tag in tags where !used.contains(tag.name) {
            let nameKey = searchKey(tag.name)
            if nameKey.hasPrefix(key) {
                nameStarts.append(TagSuggestion(tag: tag, matchedAlias: nil))
                continue
            }
            if nameKey.split(separator: "_").contains(where: { $0.hasPrefix(key) }) {
                wordStarts.append(TagSuggestion(tag: tag, matchedAlias: nil))
                continue
            }
            if let alias = tag.aliases.first(where: { searchKey($0).hasPrefix(key) }) {
                aliasStarts.append(TagSuggestion(tag: tag, matchedAlias: alias))
                continue
            }
            if nameKey.contains(key) {
                contains.append(TagSuggestion(tag: tag, matchedAlias: nil))
            }
        }
        return Array((nameStarts + wordStarts + aliasStarts + contains).prefix(limit))
    }

    struct TagToken: Equatable, Sendable {
        var start: Int
        var end: Int
        var query: String
    }

    /// The comma-separated tag being typed at `caret` (a Character offset). Mirrors `tokenAt` in
    /// src/tags.ts: commas, newlines, `|` and unescaped parentheses end a tag, `:` ends it after the
    /// caret so weights survive, and `<lora:...>` syntax is left alone.
    static func tokenAt(_ text: String, caret: Int) -> TagToken? {
        let characters = Array(text)
        guard caret >= 0, caret <= characters.count else { return nil }
        func isSeparator(_ index: Int) -> Bool {
            let character = characters[index]
            if character == "," || character == "\n" || character == "|" { return true }
            return (character == "(" || character == ")") && (index == 0 || characters[index - 1] != "\\")
        }
        var start = caret
        while start > 0 && !isSeparator(start - 1) { start -= 1 }
        while start < caret && characters[start].isWhitespace { start += 1 }
        var end = caret
        while end < characters.count && !isSeparator(end) && characters[end] != ":" { end += 1 }
        let query = String(characters[start..<caret])
        let trimmed = query.trimmingCharacters(in: .whitespaces)
        if trimmed.hasPrefix("<") || trimmed.isEmpty { return nil }
        return TagToken(start: start, end: end, query: query)
    }

    /// Tag names already written, ignoring weights, escapes and parentheses.
    static func usedTags(_ text: String) -> Set<String> {
        var result = Set<String>()
        var current = ""
        var escaped = false
        for character in text {
            if escaped { escaped = false; current.append(character); continue }
            if character == "\\" { escaped = true; continue }
            if character == "," || character == "|" {
                addTag(current, to: &result)
                current = ""
            } else {
                current.append(character)
            }
        }
        addTag(current, to: &result)
        return result
    }

    private static func addTag(_ raw: String, to result: inout Set<String>) {
        var cleaned = raw
        while let open = cleaned.firstIndex(of: "(") {
            guard let close = cleaned.firstIndex(of: ")"), close > open else { break }
            cleaned.removeSubrange(open...close)
        }
        cleaned = cleaned.replacingOccurrences(of: ":", with: " ")
        let key = searchKey(cleaned)
        if !key.isEmpty { result.insert(key) }
    }

    /// `long hair` or `long_hair`; emoticons like `^_^` keep underscores.
    static func label(_ name: String, style: TagStyle) -> String {
        if style == .spaces && name.count > 3 {
            return name.replacingOccurrences(of: "_", with: " ")
        }
        return name
    }

    /// Replaces the token with the chosen tag, returning new text and the caret after the tag and
    /// its comma. Mirrors `insertTag` in src/tags.ts.
    static func insert(_ text: String, token: TagToken, name: String, style: TagStyle) -> (text: String, caret: Int) {
        let characters = Array(text)
        // Parentheses mean weights in a prompt, so a tag like `miku_(vocaloid)` is written with escapes.
        var label = ""
        for character in Self.label(name, style: style) {
            if character == "(" || character == ")" { label.append("\\") }
            label.append(character)
        }
        let after = String(characters[min(token.end, characters.count)...])
        // Inside a weighted group or before an existing comma there is nothing to add.
        let separator = after.isEmpty ? ", " : after.hasPrefix("\n") ? "," : ""
        var existing = 0
        if after.hasPrefix(",") {
            existing = 1
            if let next = after.dropFirst().first, next == " " || next == "\t" { existing = 2 }
        }
        let prefix = String(characters[0..<token.start])
        return (prefix + label + separator + after, token.start + label.count + separator.count + existing)
    }

    /// 4974288 becomes 5.0M, 651387 becomes 651k.
    static func formatCount(_ count: Int) -> String {
        switch count {
        case 1_000_000...: return String(format: "%.1fM", Double(count) / 1_000_000)
        case 1_000...: return String(format: "%dk", count / 1_000)
        default: return String(count)
        }
    }
}
