import Foundation

// MARK: - Danbooru tags (mirrors src/tags.ts)

struct DanbooruTag: Identifiable, Equatable, Sendable {
    var id: String { name }
    var name: String
    var category: Int
    var count: Int
    var aliases: [String]
    var nameKey: String
    var aliasKeys: [String]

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
        let trimmed = text.lowercased().filter { $0 != "\\" }.trimmingCharacters(in: .whitespacesAndNewlines)
        var key = ""
        var lastWasSeparator = false
        for character in trimmed {
            let separator = character.isWhitespace || character == "_"
            if !separator || !lastWasSeparator { key.append(separator ? "_" : character) }
            lastWasSeparator = separator
        }
        return key
    }

    /// Parses tag CSV rows and orders them by post count. Accepts LF, CRLF and a UTF-8 BOM.
    static func parse(csv: String) -> [DanbooruTag] {
        let csv = csv.first == "\u{FEFF}" ? csv.dropFirst() : csv[...]
        var tags: [DanbooruTag] = []
        var names = Set<String>()
        for line in csv.split(whereSeparator: { $0.isNewline }) {
            let fields = splitCsvLine(line)
            guard fields.count >= 3,
                  let category = Int(fields[1].trimmingCharacters(in: .whitespaces)),
                  let count = Int(fields[2].trimmingCharacters(in: .whitespaces)),
                  category >= 0, count >= 0
            else { continue }
            let name = fields[0].trimmingCharacters(in: .whitespaces)
            let key = searchKey(name)
            guard !key.isEmpty, names.insert(key).inserted else { continue }
            let aliases = fields.dropFirst(3).joined(separator: ",").split(separator: ",")
                .map { $0.trimmingCharacters(in: .whitespaces) }
                .filter { !$0.isEmpty }
            tags.append(DanbooruTag(name: name, category: category, count: count, aliases: aliases,
                                    nameKey: key, aliasKeys: aliases.map(searchKey)))
        }
        return tags.sorted { $0.count > $1.count }
    }

    private static func splitCsvLine(_ line: Substring) -> [String] {
        var fields: [String] = []
        var field = ""
        var quoted = false
        var index = line.startIndex
        while index < line.endIndex {
            let character = line[index]
            line.formIndex(after: &index)
            if character == #"""# {
                if quoted, index < line.endIndex, line[index] == #"""# {
                    field.append(#"""#)
                    line.formIndex(after: &index)
                } else {
                    quoted.toggle()
                }
            } else if character == ",", !quoted {
                fields.append(field)
                field = ""
            } else {
                field.append(character)
            }
        }
        guard !quoted else { return [] }
        fields.append(field)
        return fields
    }

    /// Rank name prefixes, word starts, alias prefixes and substrings, in post-count order.
    static func search(_ tags: [DanbooruTag], query: String, limit: Int) -> [TagSuggestion] {
        let key = searchKey(query)
        guard limit > 0, key.filter({ $0 != "_" }).count >= 2 else { return [] }
        let needle = query.last?.isWhitespace == true && !key.hasSuffix("_") ? key + "_" : key
        let wordNeedle = "_" + needle
        let matchSubstring = needle.count >= 3
        var groups = Array(repeating: [TagSuggestion](), count: 4)
        for tag in tags {
            if Task.isCancelled { return [] }
            let need1 = max(0, limit - groups[0].count)
            let need2 = max(0, need1 - groups[1].count)
            let need3 = max(0, need2 - groups[2].count)
            var alias: String?
            let group: Int
            if tag.nameKey.hasPrefix(needle) {
                group = 0
            } else if groups[1].count < need1, tag.nameKey.contains(wordNeedle) {
                group = 1
            } else if groups[2].count < need2,
                      let index = tag.aliasKeys.firstIndex(where: { $0.hasPrefix(needle) }) {
                group = 2
                alias = tag.aliases[index]
            } else if matchSubstring, groups[3].count < need3, tag.nameKey.contains(needle) {
                group = 3
            } else {
                continue
            }
            groups[group].append(TagSuggestion(tag: tag, matchedAlias: alias))
            if group == 0 && groups[0].count >= limit { break }
        }
        return Array(groups.joined().prefix(limit))
    }

    /// Character offsets. Mirrors `TagToken` in crates/comfy-core/src/tags.rs.
    struct TagToken: Equatable, Sendable {
        /// Start of the tag being typed, after any separator and leading whitespace.
        var start: Int
        /// The caret. `query` is the text from `start` to here.
        var caret: Int
        /// End of the word the caret sits in: the next whitespace, separator or colon.
        /// `insert` replaces up to here only when the chosen tag holds that whole word.
        var end: Int
        var query: String
    }

    /// Commas, newlines, pipes and unescaped parentheses delimit the tag. The caret is a
    /// Character offset. Mirrors `token_at` in crates/comfy-core/src/tags.rs.
    static func tokenAt(_ text: String, caret: Int) -> TagToken? {
        let characters = Array(text)
        guard caret >= 0, caret <= characters.count else { return nil }
        func isSeparator(_ index: Int) -> Bool {
            let character = characters[index]
            if character == "," || character.isNewline || character == "|" { return true }
            return (character == "(" || character == ")") && (index == 0 || characters[index - 1] != "\\")
        }
        var start = caret
        while start > 0 && !isSeparator(start - 1) { start -= 1 }
        while start < caret && characters[start].isWhitespace { start += 1 }
        var end = caret
        while end < characters.count, !characters[end].isWhitespace, !isSeparator(end), characters[end] != ":" {
            end += 1
        }
        let query = String(characters[start..<caret])
        let trimmed = query.trimmingCharacters(in: .whitespaces)
        if trimmed.hasPrefix("<") || trimmed.isEmpty { return nil }
        return TagToken(start: start, caret: caret, end: end, query: query)
    }

    /// Tag names already written, ignoring weights, escapes and parentheses.
    static func usedTags(_ text: String, excluding token: TagToken) -> Set<String> {
        let characters = Array(text)
        var result = Set<String>()
        var start = 0
        for end in 0...characters.count {
            if end < characters.count,
               characters[end] != ",", characters[end] != "|", !characters[end].isNewline { continue }
            defer { start = end + 1 }
            guard !(start <= token.start && token.start < end) else { continue }
            let bare = (start..<end).compactMap { index -> Character? in
                let character = characters[index]
                if character == "(" || character == ")", index == start || characters[index - 1] != "\\" {
                    return nil
                }
                return character
            }
            var cleaned = String(bare).trimmingCharacters(in: .whitespaces)
            if let colon = cleaned.lastIndex(of: ":"), Double(cleaned[cleaned.index(after: colon)...]) != nil {
                cleaned = String(cleaned[..<colon])
            }
            let key = searchKey(cleaned)
            if !key.isEmpty { result.insert(key) }
        }
        return result
    }

    /// `long hair` or `long_hair`; emoticons like `^_^` keep underscores.
    static func label(_ name: String, style: TagStyle) -> String {
        if style == .spaces && name.count > 3 {
            return name.replacingOccurrences(of: "_", with: " ")
        }
        return name
    }

    /// True when `name` starts with `typed` or has a word that does, so replacing `typed`
    /// through the end of the caret's word loses nothing the user wrote.
    private static func tagHoldsWord(_ name: String, typed: String) -> Bool {
        let tag = searchKey(name)
        let key = searchKey(typed)
        return !key.isEmpty && (tag.hasPrefix(key) || tag.contains("_" + key))
    }

    /// Replaces the typed part of the tag with `name`, returning new text and the caret after the
    /// tag and its separator. Only the text from `token.start` to the caret is replaced, plus the
    /// rest of the caret's word when the tag holds that whole word (`lo|ng` becomes `long hair`,
    /// but `hat|smile` keeps `smile`). Nothing after whitespace or a separator is removed. Weights
    /// and closing parentheses stay attached; other text that follows gets `, ` first.
    /// Mirrors `insert_tag` in crates/comfy-core/src/tags.rs.
    static func insert(_ text: String, token: TagToken, name: String, style: TagStyle) -> (text: String, caret: Int) {
        let characters = Array(text)
        // Parentheses mean weights in a prompt, so a tag like `miku_(vocaloid)` is written with escapes.
        var label = ""
        for character in Self.label(name, style: style) {
            if character == "(" || character == ")" { label.append("\\") }
            label.append(character)
        }
        let start = min(max(token.start, 0), characters.count)
        let caret = min(max(token.caret, start), characters.count)
        let wordEnd = min(max(token.end, caret), characters.count)
        let replaceEnd = wordEnd > caret && tagHoldsWord(name, typed: String(characters[start..<wordEnd])) ? wordEnd : caret
        let following = characters[replaceEnd...]
        let rest = following.drop(while: { $0 == " " || $0 == "\t" })
        let separator: String
        let after: ArraySlice<Character>
        if rest.isEmpty {
            (separator, after) = (", ", rest)
        } else if rest.first == "," {
            (separator, after) = ("", rest)
        } else if rest.first?.isNewline == true {
            (separator, after) = (",", rest)
        } else if let first = rest.first, first == ":" || first == ")" || first == "|" {
            // A weight, a closing parenthesis or a pipe stays attached, spacing untouched.
            (separator, after) = ("", following)
        } else {
            (separator, after) = (", ", rest)
        }
        var existing = 0
        if after.first == "," {
            existing = 1
            if let next = after.dropFirst().first, next == " " || next == "\t" { existing = 2 }
        }
        let prefix = String(characters[0..<start])
        return (prefix + label + separator + String(after), start + label.count + separator.count + existing)
    }

    /// 4974288 becomes 5.0M, 651387 becomes 651k.
    static func formatCount(_ count: Int) -> String {
        switch count {
        case 1_000_000...: return String(format: "%.1fM", Double(count) / 1_000_000)
        case 10_000...: return String(format: "%.0fk", Double(count) / 1_000)
        case 1_000...: return String(format: "%.1fk", Double(count) / 1_000)
        default: return String(count)
        }
    }
}
