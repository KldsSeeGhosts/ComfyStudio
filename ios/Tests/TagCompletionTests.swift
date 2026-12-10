import Foundation
import XCTest
@testable import ComfyStudio

/// Runs the tag autocomplete table shared with the desktop app
/// (`crates/comfy-core/testdata/tag_completion_cases.json`, also run by `tags.rs`).
final class TagCompletionTests: XCTestCase {
    private struct Fixture: Decodable {
        var tags: String
        var cases: [Case]
    }

    private struct Case: Decodable {
        var name: String
        var text: String
        var pick: String
        var style: String?
        var expect: String?
    }

    private static let mark: Character = "\u{2038}"

    func testSharedTagCompletionCases() throws {
        let url = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .appendingPathComponent("../../crates/comfy-core/testdata/tag_completion_cases.json")
            .standardizedFileURL
        let fixture = try JSONDecoder().decode(Fixture.self, from: Data(contentsOf: url))
        let tags = TagIndex.parse(csv: fixture.tags)
        XCTAssertFalse(tags.isEmpty)
        var failures: [String] = []
        for item in fixture.cases {
            let caret = try XCTUnwrap(item.text.firstIndex(of: Self.mark), item.name)
            let offset = item.text.distance(from: item.text.startIndex, to: caret)
            var text = item.text
            text.remove(at: caret)
            let style: TagStyle = item.style == "underscores" ? .underscores : .spaces
            var got: String?
            if let token = TagIndex.tokenAt(text, caret: offset),
               TagIndex.search(tags, query: token.query, limit: 12).contains(where: { $0.tag.name == item.pick }) {
                let result = TagIndex.insert(text, token: token, name: item.pick, style: style)
                var marked = result.text
                let index = marked.index(marked.startIndex, offsetBy: result.caret)
                marked.insert(Self.mark, at: index)
                got = marked
            }
            if got != item.expect {
                failures.append("\(item.name): \(item.text.debugDescription) gave \(got.debugDescription), expected \(item.expect.debugDescription)")
            }
        }
        XCTAssert(failures.isEmpty, "\n" + failures.joined(separator: "\n"))
    }
}
