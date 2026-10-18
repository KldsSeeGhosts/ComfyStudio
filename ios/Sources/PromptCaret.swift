import Foundation

/// `TagIndex` counts `Character`s; `UITextView` reports UTF-16 offsets. These convert both ways.
enum PromptCaret {
    static func characterIndex(in text: String, utf16Offset: Int) -> Int? {
        guard utf16Offset >= 0 else { return nil }
        var offset = 0
        var index = text.startIndex
        while offset < utf16Offset, index < text.endIndex {
            offset += text[index].utf16.count
            index = text.index(after: index)
        }
        guard offset == utf16Offset else { return nil }
        return text.distance(from: text.startIndex, to: index)
    }

    static func utf16Offset(in text: String, characterIndex: Int) -> Int? {
        guard characterIndex >= 0,
              let index = text.index(text.startIndex, offsetBy: characterIndex, limitedBy: text.endIndex)
        else { return nil }
        return text[text.startIndex..<index].utf16.count
    }
}
