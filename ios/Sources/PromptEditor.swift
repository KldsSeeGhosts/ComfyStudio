import SwiftUI
import UIKit

// MARK: - Prompt editor (design spec section 6.4)

/// Tag-aware prompt field. A `UITextView` rather than `TextEditor`, because tag suggestions need
/// the caret range and an exact replacement, plus a keyboard suggestion strip as an accessory view.
struct PromptEditor: View {
    @Binding var text: String
    var negative: Bool
    /// Height bounds; nil keeps the defaults (132 or 72 points tall, up to 40 percent of the screen).
    var minHeight: CGFloat? = nil
    var maxHeight: CGFloat? = nil
    var placeholder: String? = nil
    var onEditingChanged: ((Bool) -> Void)? = nil
    /// Stable field key for caret and focus kept in the model across remounts.
    var fieldKey: String? = nil

    /// Optional, so the editor still works when nothing injects the model: it then only loses suggestions.
    @Environment(StudioModel.self) private var model: StudioModel?
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var suggestions = PromptSuggestionState()

    var body: some View {
        ZStack(alignment: .topLeading) {
            PromptTextView(
                text: $text,
                negative: negative,
                fieldKey: fieldKey ?? (negative ? "avoid" : "prompt"),
                model: model,
                tagAvailability: model?.tagAvailability,
                tagStyle: model?.settings.tagStyle,
                tagsEnabled: model?.settings.tagSuggestions == true,
                typeSize: typeSize,
                suggestions: suggestions,
                minHeight: minHeight,
                maxHeight: maxHeight,
                onEditingChanged: onEditingChanged
            )
            if text.isEmpty {
                Text(placeholder ?? (negative ? "What to avoid" : "Describe the image"))
                    .font(negative ? .subheadline : .body)
                    .foregroundStyle(Palette.text3)
                    .allowsHitTesting(false)
            }
        }
    }
}

// MARK: - Text view

private struct PromptTextView: UIViewRepresentable {
    @Binding var text: String
    var negative: Bool
    var fieldKey: String
    var model: StudioModel?
    var tagAvailability: StudioModel.TagAvailability?
    var tagStyle: TagStyle?
    var tagsEnabled: Bool
    var typeSize: DynamicTypeSize
    var suggestions: PromptSuggestionState
    var minHeight: CGFloat?
    var maxHeight: CGFloat?
    var onEditingChanged: ((Bool) -> Void)?

    func makeCoordinator() -> PromptEditorCoordinator {
        PromptEditorCoordinator(text: $text, negative: negative, fieldKey: fieldKey, suggestions: suggestions, model: model)
    }

    func makeUIView(context: Context) -> UITextView {
        let view = TagTextView()
        view.delegate = context.coordinator
        view.completion = context.coordinator
        view.accessibilityLabel = negative ? "Avoid" : "Prompt"
        view.backgroundColor = .clear
        view.isOpaque = false
        view.textContainerInset = .zero
        view.textContainer.lineFragmentPadding = 0
        view.tintColor = UIColor(Palette.accentText)
        view.autocorrectionType = .no
        view.autocapitalizationType = .none
        view.smartQuotesType = .no
        view.smartDashesType = .no
        view.spellCheckingType = .no
        view.adjustsFontForContentSizeCategory = true
        view.text = text
        context.coordinator.attach(to: view, typeSize: typeSize)
        return view
    }

    func updateUIView(_ uiView: UITextView, context: Context) {
        context.coordinator.text = $text
        context.coordinator.onEditingChanged = onEditingChanged
        context.coordinator.updateTags(enabled: tagsEnabled, availability: tagAvailability, style: tagStyle)
        context.coordinator.update(uiView, text: text, model: model, typeSize: typeSize)
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView: UITextView, context: Context) -> CGSize? {
        let width = proposal.width ?? uiView.bounds.width
        guard width > 0, width.isFinite else { return nil }
        let limit = max(maxHeight ?? Self.screenLimit(for: uiView), resolvedMinHeight)
        let content = uiView.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude)).height
        let scrolls = content > limit
        if uiView.isScrollEnabled != scrolls { uiView.isScrollEnabled = scrolls }
        return CGSize(width: width, height: min(max(content, resolvedMinHeight), limit))
    }

    private var resolvedMinHeight: CGFloat { minHeight ?? (negative ? 72 : 132) }

    /// The editor grows to 40 percent of the screen height, then scrolls.
    private static func screenLimit(for view: UIView) -> CGFloat {
        let scene = view.window?.windowScene
            ?? UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first
        let screenHeight = scene?.screen.bounds.height ?? 800
        return max(160, screenHeight * 0.4)
    }
}

private final class TagTextView: UITextView {
    weak var completion: PromptEditorCoordinator?

    override var keyCommands: [UIKeyCommand]? {
        let inputs = [UIKeyCommand.inputUpArrow, UIKeyCommand.inputDownArrow, "\t", "\r"]
        let commands = (inputs + [UIKeyCommand.inputEscape]).map { input in
            let action = input == UIKeyCommand.inputEscape ? #selector(escapeCompletion) : #selector(completeTag(_:))
            let command = UIKeyCommand(input: input, modifierFlags: [], action: action)
            command.wantsPriorityOverSystemBehavior = true
            return command
        }
        return commands + (super.keyCommands ?? [])
    }

    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        if action == #selector(completeTag(_:)) {
            return isFirstResponder && completion?.hasSuggestions == true
        }
        if action == #selector(escapeCompletion) {
            return isFirstResponder
        }
        return super.canPerformAction(action, withSender: sender)
    }

    @objc private func completeTag(_ command: UIKeyCommand) {
        guard let input = command.input else { return }
        completion?.handleKey(input)
    }

    @objc private func escapeCompletion() {
        completion?.dismissSuggestionsOrKeyboard()
    }
}

// MARK: - Coordinator

@MainActor
final class PromptEditorCoordinator: NSObject, UITextViewDelegate {
    /// Refreshed on every update: a stale binding's getter reads an old control value.
    var text: Binding<String>
    var onEditingChanged: ((Bool) -> Void)?
    private let negative: Bool
    private let fieldKey: String
    private let suggestions: PromptSuggestionState
    private let haptics = UISelectionFeedbackGenerator()

    private weak var textView: UITextView?
    private var model: StudioModel?
    private var searchTask: Task<Void, Never>?
    private var tagAvailability: StudioModel.TagAvailability?
    private var tagsEnabled = false
    private var tagStyle: TagStyle?
    private var searchedText: String?
    private var dismissedText: String?
    private var appliedStyleKey: String?
    private var attributes: [NSAttributedString.Key: Any] = [:]
    private var accessory: UIHostingController<PromptSuggestionStrip>?
    private var accessoryHeight: CGFloat?
    private var cleanupPaste = false

    init(text: Binding<String>, negative: Bool, fieldKey: String, suggestions: PromptSuggestionState, model: StudioModel?) {
        self.text = text
        self.negative = negative
        self.fieldKey = fieldKey
        self.suggestions = suggestions
        self.model = model
        super.init()
    }

    // MARK: Setup

    func attach(to view: UITextView, typeSize: DynamicTypeSize) {
        textView = view
        applyStyle(to: view)
        let host = UIHostingController(rootView: PromptSuggestionStrip(
            state: suggestions,
            onPick: { [weak self] in self?.pick($0) },
            onDismiss: { [weak view] in view?.resignFirstResponder() }
        ))
        let height = PromptSuggestionStrip.barHeight(for: typeSize)
        host.view.frame = CGRect(x: 0, y: 0, width: view.bounds.width, height: height)
        host.view.autoresizingMask = [.flexibleWidth]
        accessory = host
        accessoryHeight = height
        view.inputAccessoryView = host.view
        // Caret position survives remounts (workflow and model picks, layout changes).
        if let offset = model?.promptCaretOffsets[fieldKey] {
            let length = (text.wrappedValue as NSString).length
            view.selectedRange = NSRange(location: min(offset, length), length: 0)
        }
    }

    func updateTags(enabled: Bool, availability: StudioModel.TagAvailability?, style: TagStyle?) {
        guard tagsEnabled != enabled || tagAvailability != availability || tagStyle != style else { return }
        tagsEnabled = enabled
        tagAvailability = availability
        tagStyle = style
        scheduleSearch()
    }

    func update(_ view: UITextView, text: String, model: StudioModel?, typeSize: DynamicTypeSize) {
        self.model = model
        applyStyle(to: view)
        updateAccessoryHeight(typeSize, in: view)
        if view.markedTextRange == nil, view.text != text {
            let selection = view.selectedRange
            view.attributedText = NSAttributedString(string: text, attributes: attributes)
            if NSMaxRange(selection) <= (text as NSString).length { view.selectedRange = selection }
            view.typingAttributes = attributes
            scheduleSearch()
        }
        // A workflow switch that remounted this editor refocuses it once, caret restored.
        if let model, model.pendingPromptFocusRestore == fieldKey {
            model.pendingPromptFocusRestore = nil
            if let offset = model.promptCaretOffsets[fieldKey] {
                let length = (text as NSString).length
                view.selectedRange = NSRange(location: min(offset, length), length: 0)
            }
            DispatchQueue.main.async { [weak view] in view?.becomeFirstResponder() }
        }
    }

    /// Font size tracks Dynamic Type through the SwiftUI environment, so attributes are reapplied
    /// only when the style key changes (never on every keystroke).
    private func applyStyle(to view: UITextView) {
        let key = "\(negative)-\(view.traitCollection.preferredContentSizeCategory.rawValue)"
        guard key != appliedStyleKey else { return }
        appliedStyleKey = key
        let font = UIFont.preferredFont(forTextStyle: negative ? .subheadline : .body)
        let paragraph = NSMutableParagraphStyle()
        paragraph.lineSpacing = 2
        let color = UIColor(negative ? Palette.text2 : Palette.text1)
        attributes = [.font: font, .foregroundColor: color, .paragraphStyle: paragraph]
        view.font = font
        view.textColor = color
        let plain = view.text ?? ""
        let selection = view.selectedRange
        if view.markedTextRange == nil {
            view.attributedText = NSAttributedString(string: plain, attributes: attributes)
            if NSMaxRange(selection) <= (plain as NSString).length { view.selectedRange = selection }
        }
        view.typingAttributes = attributes
    }

    private func updateAccessoryHeight(_ typeSize: DynamicTypeSize, in view: UITextView) {
        let height = PromptSuggestionStrip.barHeight(for: typeSize)
        guard height != accessoryHeight else { return }
        accessoryHeight = height
        accessory?.view.frame.size.height = height
        if view.isFirstResponder { view.reloadInputViews() }
    }

    // MARK: Plain text only

    func textView(
        _ textView: UITextView,
        shouldChangeTextIn range: NSRange,
        replacementText text: String
    ) -> Bool {
        // A paste (or dictation) can carry attributes; rebuild it as plain text in didChange.
        if text.count > 1, textView.markedTextRange == nil { cleanupPaste = true }
        return true
    }

    func textViewDidChange(_ textView: UITextView) {
        if cleanupPaste, textView.markedTextRange == nil {
            cleanupPaste = false
            let full = NSRange(location: 0, length: textView.textStorage.length)
            if full.length > 0 { textView.textStorage.setAttributes(attributes, range: full) }
            textView.typingAttributes = attributes
        }
        let value = textView.text ?? ""
        if value != dismissedText { dismissedText = nil }
        text.wrappedValue = value
        scheduleSearch()
    }

    func textViewDidBeginEditing(_ textView: UITextView) {
        onEditingChanged?(true)
        model?.focusedPromptField = fieldKey
        storeCaret(textView)
        scheduleSearch()
    }

    func textViewDidEndEditing(_ textView: UITextView) {
        onEditingChanged?(false)
        if model?.focusedPromptField == fieldKey { model?.focusedPromptField = nil }
        storeCaret(textView)
        searchTask?.cancel()
        dismissedText = nil
        clearSuggestions()
    }

    func textViewDidChangeSelection(_ textView: UITextView) {
        storeCaret(textView)
        scheduleSearch()
    }

    private func storeCaret(_ textView: UITextView) {
        model?.promptCaretOffsets[fieldKey] = textView.selectedRange.location
    }

    // MARK: Suggestions

    /// Starts at 2 characters and debounces for 150ms, so the strip only reacts to a pause.
    private func scheduleSearch() {
        searchTask?.cancel()
        searchTask = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(150))
            guard !Task.isCancelled, let self else { return }
            await self.performSearch()
        }
    }

    private func performSearch() async {
        guard let view = textView,
              let model, tagsEnabled, tagAvailability == .ready,
              view.text != dismissedText,
              let token = currentToken(in: view)
        else {
            clearSuggestions()
            return
        }
        let plain = view.text ?? ""
        let tags = model.tags
        let search = Task.detached(priority: .userInitiated) { TagIndex.search(tags, query: token.query, limit: 12) }
        let results = await withTaskCancellationHandler {
            await search.value
        } onCancel: {
            search.cancel()
        }
        guard !Task.isCancelled, view.text == plain, currentToken(in: view) == token else { return }
        searchedText = plain
        suggestions.style = tagStyle ?? .spaces
        suggestions.used = TagIndex.usedTags(plain, excluding: token)
        suggestions.token = token
        suggestions.selectedIndex = nil
        suggestions.suggestions = results
        if !results.isEmpty { haptics.prepare() }
    }

    private func currentToken(in view: UITextView) -> TagIndex.TagToken? {
        let text = view.text ?? ""
        guard view.isFirstResponder, view.markedTextRange == nil, view.selectedRange.length == 0,
              let caret = PromptCaret.characterIndex(in: text, utf16Offset: view.selectedRange.location) else { return nil }
        // Suggestions start at two typed characters.
        guard let token = TagIndex.tokenAt(text, caret: caret),
              token.query.trimmingCharacters(in: .whitespaces).count >= 2 else { return nil }
        return token
    }

    var hasSuggestions: Bool {
        guard let view = textView, let token = suggestions.token else { return false }
        return tagsEnabled && tagAvailability == .ready && !suggestions.suggestions.isEmpty
            && searchedText == view.text && currentToken(in: view) == token
    }

    func dismissSuggestionsOrKeyboard() {
        if hasSuggestions {
            searchTask?.cancel()
            dismissedText = textView?.text
            clearSuggestions()
        } else {
            textView?.resignFirstResponder()
        }
    }

    func handleKey(_ input: String) {
        guard hasSuggestions else { return }
        let index = suggestions.selectedIndex ?? 0
        let count = suggestions.suggestions.count
        switch input {
        case UIKeyCommand.inputUpArrow:
            suggestions.selectedIndex = (index + count - 1) % count
        case UIKeyCommand.inputDownArrow:
            suggestions.selectedIndex = (index + 1) % count
        case "\t", "\r":
            pick(suggestions.suggestions[index])
        default:
            break
        }
    }

    private func clearSuggestions() {
        searchedText = nil
        suggestions.suggestions = []
        suggestions.token = nil
        suggestions.selectedIndex = nil
    }

    /// Inserts the tag at the caret, writes back through the binding and clears the strip.
    private func pick(_ suggestion: TagSuggestion) {
        guard hasSuggestions, let view = textView, let token = suggestions.token,
              suggestions.suggestions.contains(suggestion) else { return }
        let style = tagStyle ?? .spaces
        let plain = view.text ?? ""
        let result = TagIndex.insert(plain, token: token, name: suggestion.tag.name, style: style)
        view.attributedText = NSAttributedString(string: result.text, attributes: attributes)
        if let offset = PromptCaret.utf16Offset(in: result.text, characterIndex: result.caret) {
            view.selectedRange = NSRange(location: offset, length: 0)
        }
        view.typingAttributes = attributes
        view.scrollRangeToVisible(view.selectedRange)
        text.wrappedValue = result.text
        clearSuggestions()
        haptics.selectionChanged()
    }
}
