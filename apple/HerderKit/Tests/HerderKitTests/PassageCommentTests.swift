import Foundation
import Testing
@testable import HerderKit

struct PassageCommentTests {
    private func item(_ quote: String, _ comment: String = "") -> PassageComment {
        PassageComment(message: "turn/reply", segment: "0/text", range: NSRange(location: 0, length: quote.utf16.count),
                       quote: quote, comment: comment)
    }

    @Test func multilineQuotesIncludeBlankLines() {
        #expect(PromptText.commenting("", comments: [item("  first\n\nsecond  ", "Explain")])
                == "> first\n> \n> second\nExplain")
    }

    @Test func markdownCharactersAndMarkersStayLiteral() {
        #expect(PromptText.commenting("Next", comments: [item("**bold** `code` > quote [Pasted text #1]", "# Why?")])
                == "> **bold** `code` > quote [Pasted text #1]\n# Why?\n\nNext")
    }

    @Test func emptyCommentIsQuoteOnly() {
        #expect(PromptText.commenting("", comments: [item("passage", " \n ")]) == "> passage")
    }

    @Test func severalCommentsPrecedeOwnText() {
        #expect(PromptText.commenting("My prompt", comments: [item("one", "First"), item("two", "Second")])
                == "> one\nFirst\n\n> two\nSecond\n\nMy prompt")
    }

    @MainActor @Test func removingOnePreservesOrderAndFullQuotes() {
        let comments = PassageComments()
        let long = String(repeating: "😀abc", count: 100)
        comments.items = [item("one"), item("two"), item(long, "Third")]
        comments.remove(comments.items[1].id)
        #expect(comments.items.count == 2)
        #expect(comments.items[1].preview.hasSuffix("…"))
        #expect(comments.items[1].preview.count == 161)
        #expect(PromptText.commenting("", comments: comments.items) == "> one\n\n> " + long + "\nThird")
    }

    @Test func noCommentsLeavesPromptUntouched() {
        #expect(PromptText.commenting(" original\n", comments: []) == " original\n")
    }

    @Test func windowsAndOldMacNewlinesAreQuoted() {
        #expect(PromptText.commenting("", comments: [item("a\r\nb\rc")]) == "> a\n> b\n> c")
    }
}
