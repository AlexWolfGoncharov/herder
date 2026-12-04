import Foundation
import SwiftUI

/// A selection uses UTF-16 offsets, as both platform text views do. The segment identifies
/// the Markdown block within the message, including repeated paragraphs.
struct PassageComment: Identifiable, Equatable {
    var id = UUID()
    let message: String
    let segment: String
    let range: NSRange
    let quote: String
    var comment: String

    var preview: String {
        let trimmed = quote.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.count > 160 ? String(trimmed.prefix(160)) + "…" : trimmed
    }
}

@Observable final class PassageComments {
    var items: [PassageComment] = []

    func remove(_ id: UUID) { items.removeAll { $0.id == id } }
}

extension EnvironmentValues {
    @Entry var passageComments: PassageComments?
    @Entry var commentMessage: String?
    @Entry var commentSegment = ""
}

/// A compact field presented at the selected passage, with the same tokens as the composer.
struct PassageCommentField: View {
    let quote: String
    let submit: (String) -> Void
    let cancel: () -> Void
    @State private var text = ""
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(quote).font(Theme.meta).foregroundStyle(Theme.secondary).lineLimit(2)
            TextField("Add a comment…", text: $text)
                .textFieldStyle(.plain).font(Theme.body).foregroundStyle(Theme.text)
                .accessibilityLabel("Comment on selected passage")
                .accessibilityIdentifier("passage-comment-field")
                .focused($focused).onSubmit { submit(text) }
            HStack {
                Button(action: cancel) { Text("Cancel").hitTarget() }.keyboardShortcut(.cancelAction)
                Spacer()
                Button { submit(text) } label: { Text("Add Comment").hitTarget() }
                    .accessibilityIdentifier("add-passage-comment")
            }
            .buttonStyle(.plain).font(Theme.meta)
        }
        .padding(12).frame(idealWidth: 280, maxWidth: 320)
        .background(Theme.raised)
        .onAppear { focused = true }
    }
}

struct PassageCommentChips: View {
    let comments: PassageComments

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(comments.items) { item in
                HStack(alignment: .top, spacing: 8) {
                    Rectangle().fill(Theme.action).frame(width: 2)
                    VStack(alignment: .leading, spacing: 4) {
                        Text(item.preview).font(Theme.meta).foregroundStyle(Theme.secondary).lineLimit(3)
                        if !item.comment.isEmpty {
                            Text(item.comment).font(Theme.body).foregroundStyle(Theme.text).lineLimit(3)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    Button { comments.remove(item.id) } label: {
                        Image(systemName: "xmark").frame(width: 28, height: 28).hitTarget()
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Remove comment: \(item.preview)")
                }
                .fixedSize(horizontal: false, vertical: true)
                .padding(8).background(Theme.raised, in: .rect(cornerRadius: 8))
            }
        }
        .padding(12)
    }
}
